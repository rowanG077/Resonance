//! A child process isolates CPU-heavy cooking and captures both output streams.
use anyhow::{Context, Result};
use clap::Parser;
use resonance_importer::ImportProgress;
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
};

const PREFIX: &str = "@resonance-progress ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryStatus {
    Missing,
    Outdated,
    Ready,
}

/// The importer publishes only finished, validated libraries. Check the
/// descriptor and representative published files without opening game data.
pub fn library_status(assets: &Path) -> LibraryStatus {
    let regular_file = |name: &str| {
        let path = assets.join(name);
        resonance_content::library::reject_links(&path).is_ok()
            && fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
    };
    if !regular_file(resonance_content::library::DESCRIPTOR) {
        return LibraryStatus::Missing;
    }
    if resonance_importer::check_layout(assets).is_err() {
        return LibraryStatus::Outdated;
    }
    if regular_file("movies.collection.jsonc") && regular_file("world/world.jsonc") {
        LibraryStatus::Ready
    } else {
        LibraryStatus::Missing
    }
}

pub fn imported(assets: &Path) -> bool {
    library_status(assets) == LibraryStatus::Ready
}

pub fn worker_budget() -> usize {
    let available = thread::available_parallelism().map_or(1, |n| n.get());
    // Leave two CPUs for the renderer, input, and desktop on larger machines.
    let default = available
        .saturating_sub(if available >= 4 { 2 } else { 1 })
        .max(1);
    std::env::var("RESONANCE_IMPORT_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .map_or(default, |n| n.min(available))
}

#[derive(Parser)]
struct WorkerArgs {
    #[command(flatten)]
    source: Source,
    #[arg(long)]
    assets: PathBuf,
    #[arg(long)]
    mods: PathBuf,
    #[arg(long)]
    save_directory: Option<PathBuf>,
}

#[derive(clap::Args)]
pub struct Source {
    #[arg(long)]
    pub directory: PathBuf,
    #[arg(long)]
    pub gamecube: Option<PathBuf>,
}

/// Dispatch before initializing logging, graphics, or the crash monitor.
pub fn worker_command() -> Option<Result<()>> {
    (std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--import-worker"))).then(
        || {
            worker(WorkerArgs::parse_from(
                std::iter::once(std::ffi::OsString::from("resonance-import-worker"))
                    .chain(std::env::args_os().skip(2)),
            ))
        },
    )
}

fn emit(progress: ImportProgress) {
    println!(
        "{PREFIX}{}",
        serde_json::to_string(&progress).expect("serialize import progress")
    );
}

fn worker(args: WorkerArgs) -> Result<()> {
    if let Some(root) = args
        .save_directory
        .or_else(|| resonance_persistence::default_directory().ok())
    {
        for name in ["saves", "quicksaves", "backups"] {
            resonance_importer::check_separate_directory(
                &root.join(name),
                &[&args.assets, &args.mods],
            )?;
        }
    }
    resonance_steam_importer::import(
        &args.source.directory,
        &args.assets,
        &args.mods,
        args.source.gamecube.as_deref(),
        &emit,
    )
}

pub enum Message {
    Progress(ImportProgress),
    Output(String),
}

pub struct Job {
    child: Child,
    messages: Mutex<Receiver<Message>>,
    output_closed: bool,
}

impl Job {
    pub fn start(
        source: &Source,
        assets: &Path,
        mods: &Path,
        save_directory: Option<&Path>,
        workers: usize,
    ) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("--import-worker")
            .arg("--assets")
            .arg(assets)
            .arg("--mods")
            .arg(mods)
            .arg("--directory")
            .arg(&source.directory);
        if let Some(disc) = &source.gamecube {
            command.arg("--gamecube").arg(disc);
        }
        if let Some(root) = save_directory {
            command.arg("--save-directory").arg(root);
        }
        let mut child = command
            .env("RESONANCE_IMPORT_WORKERS", workers.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("start background importer")?;
        let (tx, rx) = mpsc::sync_channel(2048);
        read_output(child.stdout.take().unwrap(), tx.clone(), true);
        read_output(child.stderr.take().unwrap(), tx, false);
        Ok(Self {
            child,
            messages: Mutex::new(rx),
            output_closed: false,
        })
    }

    pub fn drain(&mut self) -> Vec<Message> {
        let receiver = self.messages.lock().unwrap();
        let mut messages = Vec::new();
        for _ in 0..4096 {
            match receiver.try_recv() {
                Ok(message) => messages.push(message),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.output_closed = true;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        messages
    }
    pub fn status(&mut self) -> std::io::Result<Option<ExitStatus>> {
        // Reap promptly, but retain the readers until both streams reach EOF.
        // In particular, the final error context must not disappear on exit.
        Ok(self.child.try_wait()?.filter(|_| self.output_closed))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_output(input: impl Read + Send + 'static, tx: SyncSender<Message>, structured: bool) {
    thread::spawn(move || {
        let mut input = BufReader::new(input);
        loop {
            // Bound individual lines as well as the channel and on-screen log.
            let mut bytes = Vec::new();
            match input.by_ref().take(16 * 1024).read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&bytes).trim_end().to_owned();
            let event = if structured {
                line.strip_prefix(PREFIX)
                    .and_then(|s| serde_json::from_str(s).ok())
            } else {
                None
            };
            let message = event
                .map(Message::Progress)
                .unwrap_or_else(|| Message::Output(line));
            if tx.send(message).is_err() {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    use resonance_content::library::{DESCRIPTOR, GAME, VERSION};

    #[test]
    fn invalid_optional_disc_is_rejected_before_publication() -> Result<()> {
        let root = tempfile::tempdir()?;
        let disc = root.path().join("invalid.iso");
        fs::write(&disc, b"invalid image")?;
        let assets = root.path().join("assets");
        fs::create_dir(&assets)?;
        fs::write(assets.join("keep"), b"previous import")?;
        let error = worker(WorkerArgs {
            source: Source {
                directory: root.path().join("installation"),
                gamecube: Some(disc),
            },
            assets: assets.clone(),
            mods: root.path().join("mods"),
            save_directory: Some(root.path().join("player")),
        })
        .unwrap_err();
        assert!(format!("{error:#}").contains("open disc image"));
        assert_eq!(fs::read(assets.join("keep"))?, b"previous import");
        Ok(())
    }

    #[test]
    fn readiness_checks_layout_and_published_collections() -> Result<()> {
        let root = tempfile::tempdir()?;
        let assets = root.path().join("assets");
        assert_eq!(library_status(&assets), LibraryStatus::Missing);
        resonance_importer::descriptor::cook(&assets)?;
        assert!(!imported(&assets));
        for path in ["movies.collection.jsonc", "world/world.jsonc"] {
            fs::create_dir_all(assets.join(path).parent().unwrap())?;
            fs::write(assets.join(path), b"{}")?;
        }
        assert!(imported(&assets));
        for version in [VERSION - 1, VERSION + 1] {
            fs::write(
                assets.join(DESCRIPTOR),
                serde_json::to_vec(&serde_json::json!({"version": version, "game": GAME}))?,
            )?;
            assert_eq!(library_status(&assets), LibraryStatus::Outdated);
        }
        Ok(())
    }

    #[test]
    fn failed_reimport_preserves_the_installed_library_and_source() -> Result<()> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join("installation");
        fs::create_dir(&directory)?;
        let exe = directory.join("TOS.exe");
        fs::write(&exe, b"incomplete executable fixture")?;
        let assets = root.path().join("assets");
        fs::create_dir(&assets)?;
        fs::write(assets.join("previous.ktx2"), b"old texture")?;
        fs::write(
            assets.join(DESCRIPTOR),
            serde_json::to_vec(&serde_json::json!({"version": VERSION - 1, "game": GAME}))?,
        )?;
        let error = worker(WorkerArgs {
            source: Source {
                directory,
                gamecube: None,
            },
            assets: assets.clone(),
            mods: root.path().join("mods"),
            save_directory: Some(root.path().join("player")),
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("read Steam executable"),
            "{error:#}"
        );
        assert_eq!(library_status(&assets), LibraryStatus::Outdated);
        assert_eq!(fs::read(assets.join("previous.ktx2"))?, b"old texture");
        assert_eq!(fs::read(exe)?, b"incomplete executable fixture");
        Ok(())
    }
}
