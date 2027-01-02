#[cfg(feature = "player")]
use clap::ArgGroup;
use clap::Parser;
#[cfg(feature = "player")]
use resonance_presentation::{
    self as presentation, CaptureAt, PerformanceOptions, RunOptions, SaveOptions,
};
use std::path::PathBuf;

mod assets;
#[cfg(feature = "player")]
mod crash_dumps;
#[cfg(feature = "player")]
mod logging;

#[derive(Parser)]
#[command(version, about = "Resonance — Tales of Symphonia reimplementation")]
#[cfg_attr(not(feature = "player"), command(arg_required_else_help = true))]
struct Args {
    #[command(subcommand)]
    command: Option<assets::Command>,
    #[arg(long, default_value = "local/steam-assets")]
    assets: PathBuf,
    /// Automatic numbered mods, loaded before explicit --mod directories.
    #[arg(long, default_value = "local/mods")]
    mods_directory: PathBuf,
    /// Skip automatic mods (explicit --mod directories still apply).
    #[arg(long)]
    no_default_mods: bool,
    /// Enable a mod directory. Repeat in priority order, last wins.
    #[arg(long = "mod", value_name = "PATH")]
    mods: Vec<PathBuf>,
    /// Check metadata, patch scripts and links without launching. Optionally explain one asset.
    #[arg(long, value_name = "PATH_OR_NAME")]
    check_mods: Option<Option<String>>,
    /// With --check-mods, try every installed text and voice language combination.
    #[arg(long, requires = "check_mods")]
    all_languages: bool,
    #[cfg(feature = "player")]
    #[command(flatten)]
    player: Player,
}

#[cfg(feature = "player")]
#[derive(clap::Args)]
#[command(group(ArgGroup::new("checkpoint")
    .args(["tick", "movie_frame", "boot_frame", "load", "test_overworld"])))]
#[command(group(ArgGroup::new("recording")
    .args(["record_music", "record_playthrough"])
    .conflicts_with_all(["checkpoint", "capture"])))]
#[command(group(ArgGroup::new("inspection")
    .args(["check_mods", "preview_effect", "preview_skit"])
    .conflicts_with_all(["checkpoint", "recording"])))]
struct Player {
    /// Loop a named battle effect. R reloads, Space pauses, arrows step.
    #[arg(long, value_name = "BANK#PROGRAM")]
    preview_effect: Option<String>,
    /// Play a skit without a save. R reloads, Space pauses, Left/Right step, I lists visible cutouts.
    #[arg(long, value_name = "SKIT")]
    preview_skit: Option<String>,
    /// Directory for player saves.
    #[arg(long)]
    save_directory: Option<PathBuf>,
    /// Start from a free-exploration save, without replaying the opening.
    #[arg(long)]
    load: Option<PathBuf>,
    /// Temporary playground: start above Sylvarant on unlocked Rheairds.
    #[arg(long)]
    test_overworld: bool,
    /// Resolve encounters as victories for exploration testing.
    #[arg(long)]
    skip_battles: bool,
    /// Override the saved render resolution at startup (WIDTHxHEIGHT).
    #[arg(long, conflicts_with_all = ["capture", "recording"])]
    resolution: Option<presentation::Resolution>,
    /// Use the original vertex lighting and contact shadows without added light sources.
    #[arg(long)]
    classic_lighting: bool,
    /// Record the player's music/cue source to WAV without any window/audio device.
    #[arg(long)]
    record_music: Option<PathBuf>,
    /// Record rendered movie/title checkpoints and their mixed audio, without devices.
    #[arg(long, conflicts_with = "reveal")]
    record_playthrough: Option<PathBuf>,
    /// Title updates to record after the opening finishes.
    #[arg(long, requires = "record_playthrough", default_value_t = 1000)]
    record_title_ticks: u32,
    #[arg(long, requires = "record_music", default_value_t = 1280000)]
    audio_frames: u32,
    /// Add a cue request to recording, e.g. --audio-cue 487360:navigate.
    #[arg(long, requires = "record_music")]
    audio_cue: Vec<presentation::CueEvent>,
    /// Render one title tick to a PNG without a window or audio device.
    #[arg(long, requires = "capture")]
    tick: Option<u32>,
    /// Presentation clock at title entry for deterministic recordings.
    #[arg(long, conflicts_with = "record_music")]
    presentation_start: Option<u32>,
    /// Play a native title input fixture.
    #[arg(long, conflicts_with = "reveal")]
    replay: Option<PathBuf>,
    #[arg(long, requires = "checkpoint")]
    capture: Option<PathBuf>,
    /// Play the opening movie to this frame and capture a held PNG without devices.
    #[arg(long, requires = "capture")]
    movie_frame: Option<u32>,
    /// Run the startup logos to this update and capture a held PNG without devices.
    #[arg(long, requires = "capture", conflicts_with = "skip_intro")]
    boot_frame: Option<u32>,
    /// Start directly at the title scene (also implied by --tick).
    #[arg(long, conflicts_with_all = ["movie_frame", "record_music"])]
    skip_intro: bool,
    /// Reveal the menu immediately (development checkpoint).
    #[arg(long)]
    reveal: bool,
    /// Disable speaker output. Capture mode disables the audio device entirely.
    #[arg(long)]
    silent: bool,
    /// Stop on missing or unsupported content instead of logging and continuing.
    #[arg(long)]
    paranoid: bool,
    /// Keep text crash reports, but disable the native minidump monitor.
    #[arg(long)]
    no_crash_dumps: bool,
    /// Show wall-clock FPS, frame-time percentiles and low FPS (F3 toggles).
    #[arg(long, conflicts_with_all = ["capture", "recording"])]
    perf_overlay: bool,
    /// Smooth game-rendered scenes toward an isolated next tick using current input.
    #[arg(long, conflicts_with_all = ["capture", "recording", "replay"])]
    speculative: bool,
    /// Stream frame timings and rolling summaries to a new JSONL file.
    #[arg(long, conflicts_with = "record_music")]
    perf_dump: Option<PathBuf>,
}

#[cfg(feature = "player")]
impl Player {
    fn capture_target(&self) -> Option<CaptureAt> {
        self.tick
            .map(CaptureAt::TitleTick)
            .or_else(|| self.movie_frame.map(CaptureAt::MovieFrame))
            .or_else(|| self.boot_frame.map(CaptureAt::BootTick))
            .or_else(|| {
                (self.load.is_some() && self.capture.is_some()).then_some(CaptureAt::LoadedScene)
            })
    }
}

fn main() -> anyhow::Result<()> {
    #[cfg(feature = "player")]
    if crash_dumps::command()? {
        return Ok(());
    }
    let mut args = Args::parse();
    if args.run_asset_command()? {
        return Ok(());
    }
    #[cfg(not(feature = "player"))]
    anyhow::bail!("choose an asset or mod command or build with the player feature");
    #[cfg(feature = "player")]
    launch(args)
}

#[cfg(feature = "player")]
fn launch(args: Args) -> anyhow::Result<()> {
    // SAFETY: the player has not started worker threads or installed plugins yet.
    // Authoring commands keep Rust's opt-in backtraces.
    if std::env::var_os("RUST_LIB_BACKTRACE").is_none() {
        unsafe { std::env::set_var("RUST_LIB_BACKTRACE", "1") };
    }
    let reports = logging::init();
    let _dumps = if args.player.no_crash_dumps {
        None
    } else {
        crash_dumps::install(&reports)
    };
    let result = run(args.player, args.assets, args.mods);
    if let Err(error) = &result {
        bevy::log::error!("{error:#}");
        reports.error(error);
    } else {
        bevy::log::info!("Resonance exited normally");
    }
    result
}

#[cfg(feature = "player")]
fn run(mut args: Player, assets: PathBuf, mods: Vec<PathBuf>) -> anyhow::Result<()> {
    // Background page collapse can stall both the game and render threads on the memory-map lock.
    #[cfg(target_os = "linux")]
    {
        let disable: libc::c_ulong = 1;
        let unused: libc::c_ulong = 0;
        // SAFETY: PR_SET_THP_DISABLE takes four unsigned longs and no pointers.
        if unsafe { libc::prctl(libc::PR_SET_THP_DISABLE, disable, unused, unused, unused) } == -1 {
            let error = std::io::Error::last_os_error();
            bevy::log::warn!("Could not disable transparent huge pages for Resonance: {error}");
        }
    }

    bevy::log::info!(
        assets = ?assets, mods = ?mods,
        load = ?args.load, saves = ?args.save_directory, resolution = ?args.resolution,
        silent = args.silent, paranoid = args.paranoid, capture = ?args.capture,
        classic_lighting = args.classic_lighting,
        "Launch options"
    );
    if let Some(key) = args.preview_effect {
        return presentation::preview_effect(assets, mods, key);
    }
    if let Some(key) = args.preview_skit {
        return presentation::preview_skit(assets, mods, key, args.silent);
    }
    // Keep the fixture and default save slots alive for this run only. The
    // ordinary checkpoint loader then owns rendering, audio and flight input.
    let _playground = if args.test_overworld {
        let directory = tempfile::tempdir()?;
        let checkpoint = directory.path().join("rheairds.json");
        presentation::prepare_overworld_test_fixture(&assets, &mods, &checkpoint)?;
        args.load = Some(checkpoint);
        args.save_directory
            .get_or_insert_with(|| directory.path().join("saves"));
        Some(directory)
    } else {
        None
    };
    if let Some(output) = &args.record_music {
        return presentation::record_title_music(
            &assets,
            &mods,
            output,
            args.audio_frames,
            !args.skip_intro,
            &args.audio_cue,
        );
    }
    let capture_at = args.capture_target();
    presentation::run(
        RunOptions {
            saves: SaveOptions {
                directory: args.save_directory,
                load: args.load,
            },
            assets,
            mods,
            capture_at,
            presentation_start: args.presentation_start,
            replay: args.replay,
            capture: args.capture,
            reveal: args.reveal,
            silent: args.silent,
            paranoid: args.paranoid,
            skip_intro: args.skip_intro,
            skip_battles: args.skip_battles || args.test_overworld,
            allow_incomplete_scripts: args.test_overworld,
            record_playthrough: args.record_playthrough,
            record_title_ticks: args.record_title_ticks,
            speculative: args.speculative,
            classic_lighting: args.classic_lighting,
        },
        PerformanceOptions {
            overlay: args.perf_overlay,
            dump: args.perf_dump,
        },
        args.resolution,
    )
}

#[cfg(all(test, feature = "player"))]
mod tests {
    use super::*;
    use std::{
        fs,
        path::Path,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    const CHILD_ROOT: &str = "RESONANCE_TEST_CHILD_TEMP";

    pub(super) fn child_root() -> Option<PathBuf> {
        std::env::var_os(CHILD_ROOT).map(PathBuf::from)
    }

    /// Isolate the global logger, panic hook and crash handler. Reap a hung
    /// child before failing so a watchdog regression cannot block the suite.
    pub(super) fn child(
        name: &str,
        directory: &Path,
        env: &[(&str, &str)],
        mut poll: impl FnMut(),
        timeout: u64,
        interval_ms: u64,
    ) -> bool {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(CHILD_ROOT, directory)
            .envs(env.iter().copied())
            .stdout(Stdio::null())
            .stderr(fs::File::create(directory.join("stderr")).unwrap())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(timeout);
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().unwrap() {
                return status.success();
            }
            poll();
            std::thread::sleep(Duration::from_millis(interval_ms));
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("child timed out: {name} {env:?}");
    }

    fn parse(options: &str) -> Args {
        Args::try_parse_from(std::iter::once("resonance").chain(options.split_ascii_whitespace()))
            .unwrap()
    }
    fn check_capture(args: &Args) {
        assert!(matches!(
            args.player.capture_target(),
            Some(CaptureAt::LoadedScene)
        ));
    }

    #[test]
    fn mods_keep_command_line_precedence_with_saves_and_captures() {
        let args =
            parse("--mod mods/translation --mod mods/music --load save.json --capture field.png");
        assert_eq!(
            args.mods,
            ["mods/translation", "mods/music"].map(PathBuf::from)
        );
        check_capture(&args);
        for mode in ["--record-music track.wav", "--test-overworld"] {
            let args = parse(&format!("--mod mods/music {mode}"));
            assert_eq!(args.mods, [PathBuf::from("mods/music")]);
        }
    }

    #[test]
    fn loaded_save_capture_uses_the_scene_runner_but_play_does_not() {
        let args = parse("--load save.json --capture field.png --classic-lighting");
        check_capture(&args);
        assert!(args.player.classic_lighting);
        assert!(!parse("").player.classic_lighting);
        assert!(parse("--load save.json").player.capture_target().is_none());
    }

    #[test]
    fn diagnostics_are_tolerant_unless_paranoid_is_requested() {
        assert!(!parse("").player.paranoid);
        assert!(parse("--paranoid").player.paranoid);
    }
}
