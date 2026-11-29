//! Repeatable Dolphin input fixtures and explicit image comparisons.
mod audio;
mod content;
mod dialogue;
mod inventory_fixture;
mod pair;
mod video;
use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn sha256(bytes: &[u8]) -> String {
    hash_text(Sha256::digest(bytes).into())
}
fn hash_text(digest: [u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Parser)]
#[command(about = "Resonance Dolphin oracle tools")]
struct Args {
    #[command(subcommand)]
    command: Command,
}
// Keep each command's arguments, help and implementation together. Clap
// handles validation and conversion before any command can touch an output.
macro_rules! commands {
    ($(#[doc = $help:expr] $name:ident {
        $($(#[$attr:meta])* $arg:ident: $ty:ty),* $(,)?
    } => $run:expr;)+) => {
        #[derive(Subcommand)]
        enum Command {
            $(#[doc = $help] $name { $($(#[$attr])* $arg: $ty),* },)+
        }
        fn main() -> Result<()> {
            match Args::parse().command {
                $(Command::$name { $($arg),* } => $run,)+
            }
        }
    };
}

commands! {
    /// Print the descriptor required by a synthetic content library.
    ContentDescriptor {} => {
        use resonance_content::library::{Descriptor, GAME, VERSION};
        let descriptor = Descriptor { version: VERSION, game: GAME.into() };
        println!("{}", serde_json::to_string(&descriptor)?);
        Ok(())
    };
    /// Inspect a metadata document or bank#member binding in its effective library generation.
    ObserveDocument {
        #[arg(long)] assets: PathBuf,
        #[arg(long)] path: String,
    } => content::observe(&assets, |s| content::document(s, &path));
    /// Capture the current selected enemy inputs for an independent native observation.
    ObserveEnemy {
        #[arg(long)] assets: PathBuf,
        #[arg(long)] original: u8,
    } => content::observe(&assets, |s| content::enemy(s, original));
    /// Observe current typed rules and the canonical files used for them.
    ObserveRules {
        #[arg(long)] assets: PathBuf,
        #[arg(long, value_enum)] domain: content::Domain,
    } => content::observe(&assets, |s| content::rules(s, domain));
    /// Prepare a selected current effect bank or stored scene for observation.
    ObserveEntry {
        #[arg(long)] assets: PathBuf,
        #[arg(long, value_enum)] kind: content::EntryKind,
        #[arg(long)] entry: String,
    } => content::observe(&assets, |s| content::entry(s, kind, &entry));
    /// Decode an observer's JSONC input with the production duplicate-key checks.
    DecodeJson { path: PathBuf } => {
        use resonance_content::library::{DESCRIPTOR, Descriptor, decode};
        ensure!(fs::symlink_metadata(&path)?.file_type().is_file(), "observer input must be a regular file");
        let bytes = fs::read(&path)?;
        if path.file_name().is_some_and(|name| name == DESCRIPTOR) {
            decode::<Descriptor>(&bytes)?.validate()?;
        }
        println!("{}", decode::<serde_json::Value>(&bytes)?);
        Ok(())
    };
    /// Render dialogue appearance variants through real scripts and compare pinned windows.
    Dialogue {
        case: PathBuf,
        #[arg(long)] output: PathBuf,
        #[arg(long)] native: Option<PathBuf>,
    } => dialogue::run(&case, &output, native.as_deref());
    /// Prepare matched menu-test inventory in copies of a Dolphin state and native save.
    InventoryFixture {
        dolphin_state: PathBuf,
        native_save: PathBuf,
        #[arg(long)] output: PathBuf,
        #[command(flatten)] changes: Box<inventory_fixture::Changes>,
        #[arg(long, default_value = "local/all-assets")] cooked: PathBuf,
    } => inventory_fixture::run(&dolphin_state, &native_save, &output, &changes, &cooked);
    /// Index lossless Dolphin video by VI timestamp and extract requested frames.
    VideoFrames {
        video: PathBuf,
        #[arg(long)] output: PathBuf,
        /// VI observation corresponding to the first presentation; negative for preroll.
        #[arg(long, default_value_t = 0, allow_hyphen_values = true)] first_vi: i64,
        #[arg(long, num_args = 1..)] vi: Vec<u32>,
    } => video::run(&video, &output, first_vi, &vi);
    /// Replay a field save and paired Dolphin state, then compare registered frames/audio.
    Pair { #[command(flatten)] options: pair::Options } => pair::run(&options);
    /// Diagnose reference-only zero gaps. Reports timing mismatch even when content matches.
    AnalyzeAudioGaps {
        #[command(flatten)] files: ComparedFiles,
        #[command(flatten)] window: audio::gaps::Window,
    } => {
        let report = audio::gaps::analyze(&files.reference, &files.actual, window)?;
        write_output(&files.output, serde_json::to_vec_pretty(&report)?)?;
        println!("Matched {} of {} source frames; see {} for silent insertions and continuous-match status",
            report.matched_source_frames, window.frames, files.output.display());
        ensure!(report.matched_source_frames == window.frames, "non-silent content difference remains");
        Ok(())
    };
    /// Compare explicit PCM windows offline; never opens an audio output device.
    CompareAudio {
        /// Subtract a baseline recording at the same reference-frame offset.
        #[arg(long)] reference_baseline: Option<PathBuf>,
        #[command(flatten)] files: ComparedFiles,
        #[command(flatten)] window: audio::Window,
    } => {
        let report = audio::compare(&files.reference, &files.actual, reference_baseline.as_deref(), &window)?;
        write_report(&files.output, &report)?;
        ensure!(report.passed, "audio comparison failed; see {}", files.output.display());
        Ok(())
    };
    /// Generate a GameCube DTM from an explicit sequence of controller polls.
    Dtm {
        case: PathBuf,
        #[arg(long)] output: PathBuf,
        /// Recorded DTM accompanying the starting Dolphin savestate.
        #[arg(long, requires = "start_poll")] prefix: Option<PathBuf>,
        /// Consumed controller polls at the checkpoint; case polls are relative.
        #[arg(long, requires = "prefix")] start_poll: Option<u32>,
    } => {
        let case = read_json(case)?;
        let bytes = match prefix {
            Some(path) => append_dtm(&case, &fs::read(path)?, start_poll.unwrap())?,
            None => encode_dtm(&case)?,
        };
        let polls = (bytes.len() - 256) / 8;
        write_output(&output, bytes)?;
        println!("Wrote {} controller polls to {}", polls, output.display());
        Ok(())
    };
    /// Compare equal-size images; writes metrics and an amplified difference.
    Compare {
        /// Also usable for small UI elements whose errors a full-frame gate can miss.
        #[arg(long, num_args = 4, value_names = ["X", "Y", "WIDTH", "HEIGHT"])] region: Vec<u32>,
        #[command(flatten)] files: ComparedFiles,
        #[arg(long, default_value_t = 0)] tolerance: u8,
        #[arg(long, default_value_t = 0.)] max_changed_fraction: f64,
    } => {
        let region = (!region.is_empty()).then(|| region.try_into().expect("Clap requires four region values"));
        let passed = compare(&files.reference, &files.actual, &files.output, tolerance, max_changed_fraction, region)?;
        ensure!(passed, "oracle comparison failed; see {}", files.output.join("comparison.json").display());
        Ok(())
    };
}

#[derive(clap::Args)]
struct ComparedFiles {
    reference: PathBuf,
    actual: PathBuf,
    #[arg(long)]
    output: PathBuf,
}

fn read_json<T: serde::de::DeserializeOwned>(path: impl AsRef<Path>) -> Result<T> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn write_output(path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(fs::write(path, bytes)?)
}

fn write_report(path: &Path, report: &impl Serialize) -> Result<()> {
    let text = serde_json::to_string_pretty(report)?;
    write_output(path, &text)?;
    println!("{text}");
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplayCase {
    game_id: String,
    polls: u32,
    #[serde(default = "default_rtc")]
    rtc: u64,
    #[serde(default)]
    from_save_state: bool,
    inputs: Vec<PollInput>,
}
fn default_rtc() -> u64 {
    1_700_000_000
}
// DTM controller bits, excluding the separate connected-controller flag.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u16)]
enum Button {
    Start = 1,
    A = 2,
    B = 4,
    X = 8,
    Y = 16,
    Z = 32,
    Up = 64,
    Down = 128,
    Left = 256,
    Right = 512,
    L = 1024,
    R = 2048,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PollInput {
    poll: u32,
    duration: u32,
    buttons: Vec<Button>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stick: Option<[u8; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    c_stick: Option<[u8; 2]>,
}

fn encode_dtm(case: &ReplayCase) -> Result<Vec<u8>> {
    let mut bytes = vec![0u8; 256];
    bytes[..4].copy_from_slice(b"DTM\x1a");
    bytes[4..10].copy_from_slice(b"GQSEAF");
    bytes[11] = 1; // Port 1, boot replay, configuration supplied separately.
    bytes[12] = u8::from(case.from_save_state);
    bytes[49..58].copy_from_slice(b"Resonance");
    bytes[129..137].copy_from_slice(&case.rtc.to_le_bytes());
    bytes[151] = 1; // Memory card in slot A.
    bytes[152] = 1; // Fresh card for boot fixtures.
    write_polls(case, bytes, case.polls)
}

fn append_dtm(case: &ReplayCase, prefix: &[u8], start_poll: u32) -> Result<Vec<u8>> {
    ensure!(
        prefix.len() >= 256
            && &prefix[..10] == b"DTM\x1aGQSEAF"
            && prefix[10] == 0
            && prefix[11] == 1,
        "checkpoint replay must be a GQSEAF GameCube DTM with only controller 1"
    );
    let count = start_poll
        .checked_add(case.polls)
        .context("poll count overflow")?;
    ensure!(count <= 1_000_000, "combined replay exceeds 1000000 polls");
    let end = 256 + start_poll as usize * 8;
    ensure!(
        end <= prefix.len(),
        "checkpoint exceeds recorded input history"
    );
    let mut bytes = prefix[..end].to_vec();
    bytes[12] = 1;
    write_polls(case, bytes, count)
}

fn write_polls(case: &ReplayCase, mut bytes: Vec<u8>, count: u32) -> Result<Vec<u8>> {
    ensure!(
        case.game_id == "GQSEAF",
        "only GQSEAF is supported by this oracle profile"
    );
    ensure!(
        (1..=1_000_000).contains(&case.polls),
        "poll count must be 1..=1000000"
    );
    for offset in [13, 21] {
        bytes[offset..offset + 8].copy_from_slice(&u64::from(count).to_le_bytes());
    }
    // No measured CPU tick endpoint for authored fixtures. End at the final
    // input record; zero here would terminate playback after its first poll.
    bytes[237..245].copy_from_slice(&u64::MAX.to_le_bytes());
    let start = bytes.len();
    bytes.resize(256 + count as usize * 8, 0);
    let polls = bytes[start..].as_chunks_mut::<8>().0;
    polls.fill([0, 0x40, 0, 0, 128, 128, 128, 128]); // Controller connected, centered sticks.
    for input in &case.inputs {
        let end = input
            .poll
            .checked_add(input.duration)
            .context("input range overflow")?;
        ensure!(
            input.duration > 0 && end <= case.polls,
            "input exceeds replay"
        );
        let bits = input
            .buttons
            .iter()
            .fold(0, |bits, button| bits | *button as u16);
        let [lo, hi] = bits.to_le_bytes();
        for poll in &mut polls[input.poll as usize..end as usize] {
            poll[0] |= lo;
            poll[1] |= hi;
            if let Some(stick) = input.stick {
                poll[4..6].copy_from_slice(&stick);
            }
            if let Some(stick) = input.c_stick {
                poll[6..8].copy_from_slice(&stick);
            }
        }
    }
    Ok(bytes)
}

/// Decode a capture pair once. Full-frame, regional and transfer-overlay
/// comparisons consume identical pixels and file identities.
struct Images {
    reference_sha256: String,
    actual_sha256: String,
    errors: RgbImage,
    tolerance: u8,
    limit: f64,
}

fn compare(
    reference: &Path,
    actual: &Path,
    output: &Path,
    tolerance: u8,
    limit: f64,
    region: Option<[u32; 4]>,
) -> Result<bool> {
    compare_excluding(reference, actual, output, tolerance, limit, region, &[])
}

fn compare_excluding(
    reference: &Path,
    actual: &Path,
    output: &Path,
    tolerance: u8,
    limit: f64,
    region: Option<[u32; 4]>,
    excluded_regions: &[[u32; 4]],
) -> Result<bool> {
    Images::open(reference, actual, tolerance, limit)?.compare(output, region, excluded_regions)
}

impl Images {
    fn open(reference: &Path, actual: &Path, tolerance: u8, limit: f64) -> Result<Self> {
        ensure!(
            (0.0..=1.0).contains(&limit),
            "changed fraction must be 0..=1"
        );
        let read = |path| -> Result<_> {
            let bytes = fs::read(path)?;
            Ok((sha256(&bytes), image::load_from_memory(&bytes)?.into_rgb8()))
        };
        let (reference_sha256, mut errors) = read(reference)?;
        let (actual_sha256, actual) = read(actual)?;
        ensure!(
            errors.dimensions() == actual.dimensions(),
            "image dimensions differ: reference {:?}, actual {:?}; use the same capture profile",
            errors.dimensions(),
            actual.dimensions()
        );
        for (r, a) in errors.iter_mut().zip(actual.iter()) {
            *r = r.abs_diff(*a);
        }
        Ok(Self {
            reference_sha256,
            actual_sha256,
            errors,
            tolerance,
            limit,
        })
    }

    fn compare(
        &self,
        output: &Path,
        region: Option<[u32; 4]>,
        excluded_regions: &[[u32; 4]],
    ) -> Result<bool> {
        use serde_json::json;
        let (width, height) = self.errors.dimensions();
        let inside_image = |[x, y, w, h]: [u32; 4]| {
            w > 0
                && h > 0
                && x.checked_add(w).is_some_and(|right| right <= width)
                && y.checked_add(h).is_some_and(|bottom| bottom <= height)
        };
        ensure!(
            excluded_regions.iter().copied().all(inside_image),
            "excluded regions must be nonempty and inside both images"
        );
        ensure!(
            region.is_none_or(inside_image),
            "comparison region must be nonempty and inside both images"
        );
        let [origin_x, origin_y, w, h] = region.unwrap_or([0, 0, width, height]);
        let mut difference = RgbImage::new(w, h);
        let (mut changed, mut pixels, mut total, mut squared, mut maximum) =
            (0u64, 0u64, 0u64, 0u64, 0u8);
        for (x, y, pixel) in difference.enumerate_pixels_mut() {
            let (x, y) = (x + origin_x, y + origin_y);
            let errors = self.errors.get_pixel(x, y).0;
            // Keep every difference visible, including explicitly excluded I/O telemetry.
            *pixel = Rgb(errors.map(|v| v.saturating_mul(4)));
            if excluded_regions.iter().any(|&[left, top, w, h]| {
                (left..left + w).contains(&x) && (top..top + h).contains(&y)
            }) {
                continue;
            }
            pixels += 1;
            changed += u64::from(errors.iter().any(|e| *e > self.tolerance));
            for error in errors {
                total += u64::from(error);
                squared += u64::from(error).pow(2);
                maximum = maximum.max(error);
            }
        }
        ensure!(pixels > 0, "exclusions leave no pixels to compare");
        let fraction = changed as f64 / pixels as f64;
        let passed = fraction <= self.limit;
        let channels = (pixels * 3) as f64;
        let mut report = json!({
            "reference_sha256": self.reference_sha256, "actual_sha256": self.actual_sha256,
            "width":width, "height":height, "compared_pixels":pixels, "tolerance":self.tolerance,
            "changed_pixels":changed, "changed_fraction":fraction, "max_channel_error":maximum,
            "mean_absolute_error":total as f64 / channels,
            "root_mean_squared_error":(squared as f64 / channels).sqrt(),
            "allowed_changed_fraction":self.limit, "passed":passed,
        });
        if let Some(region) = region {
            report["region"] = json!(region);
        }
        if !excluded_regions.is_empty() {
            report["excluded_regions"] = json!(excluded_regions);
        }
        fs::create_dir_all(output)?;
        difference.save(output.join("difference.png"))?;
        write_report(&output.join("comparison.json"), &report)?;
        Ok(passed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checkpoint_replay_preserves_history_and_replaces_only_future_input() {
        let mut case = ReplayCase {
            game_id: "GQSEAF".into(),
            polls: 6,
            rtc: 123,
            from_save_state: false,
            inputs: vec![PollInput {
                poll: 0,
                duration: 6,
                buttons: vec![Button::A],
                stick: Some([12, 234]),
                c_stick: None,
            }],
        };
        let prefix = encode_dtm(&case).unwrap();
        case.polls = 3;
        case.rtc = 456;
        case.inputs = vec![PollInput {
            poll: 1,
            duration: 1,
            buttons: vec![Button::Y],
            stick: None,
            c_stick: None,
        }];
        let resumed = append_dtm(&case, &prefix, 4).unwrap();
        assert_eq!(&resumed[256..288], &prefix[256..288]);
        assert_eq!(&resumed[288..], &encode_dtm(&case).unwrap()[256..]);
        assert_eq!(&resumed[129..137], &123u64.to_le_bytes());
        assert_eq!(&resumed[21..29], &7u64.to_le_bytes());
        assert_eq!(resumed[12], 1);
        assert!(append_dtm(&case, &prefix, 7).is_err());
        assert!(append_dtm(&case, &prefix[..12], 0).is_err());
        let mut wrong = prefix;
        wrong[11] = 3;
        assert!(append_dtm(&case, &wrong, 4).is_err());
    }
    #[test]
    fn region_comparison_detects_small_details_and_rejects_invalid_bounds() {
        let root =
            std::env::temp_dir().join(format!("resonance-image-region-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let reference = root.join("reference.png");
        let actual = root.join("actual.png");
        let output = root.join("difference");
        let mut image = RgbImage::new(20, 20);
        image.save(&reference).unwrap();
        image.put_pixel(10, 10, Rgb([20, 0, 0]));
        image.save(&actual).unwrap();
        // One wrong UI pixel is hidden by a whole-frame 1% gate.
        assert!(compare(&reference, &actual, &output, 8, 0.01, None).unwrap());
        assert!(!compare(&reference, &actual, &output, 8, 0.01, Some([10, 10, 1, 1])).unwrap());
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(output.join("comparison.json")).unwrap()).unwrap();
        assert_eq!(report["region"], serde_json::json!([10, 10, 1, 1]));
        assert_eq!(report["changed_fraction"], 1.0);
        assert_eq!(
            report["reference_sha256"],
            Sha256::digest(fs::read(&reference).unwrap())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        );
        for region in [[20, 0, 1, 1], [0, 0, 0, 1], [u32::MAX, 0, 2, 1]] {
            assert!(compare(&reference, &actual, &output, 8, 0.01, Some(region)).is_err());
            assert!(
                compare_excluding(&reference, &actual, &output, 8, 0.01, None, &[region]).is_err()
            );
        }
        assert!(
            compare_excluding(&reference, &actual, &output, 8, 0., None, &[[10, 10, 1, 1]])
                .unwrap()
        );
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(output.join("comparison.json")).unwrap()).unwrap();
        assert_eq!(report["compared_pixels"], 399);
        assert_eq!(report["changed_pixels"], 0);
        let difference = image::open(output.join("difference.png"))
            .unwrap()
            .to_rgb8();
        assert_eq!(difference.get_pixel(10, 10), &Rgb([80, 0, 0]));
        // A discrepancy outside the exception still fails, even inside a crop.
        assert!(
            !compare_excluding(
                &reference,
                &actual,
                &output,
                8,
                0.,
                Some([9, 9, 3, 3]),
                &[[9, 9, 1, 1]]
            )
            .unwrap()
        );
        assert!(
            compare_excluding(
                &reference,
                &actual,
                &output,
                8,
                0.01,
                None,
                &[[0, 0, 20, 20]]
            )
            .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn dtm_has_correct_header_and_poll_boundaries() {
        let case = ReplayCase {
            game_id: "GQSEAF".into(),
            polls: 4,
            rtc: default_rtc(),
            from_save_state: true,
            inputs: vec![PollInput {
                poll: 1,
                duration: 2,
                buttons: vec![Button::Start, Button::Down],
                stick: Some([0, 255]),
                c_stick: Some([128, 0]),
            }],
        };
        let bytes = encode_dtm(&case).unwrap();
        assert_eq!(bytes[12], 1);
        assert_eq!(bytes.len(), 288);
        assert_eq!(&bytes[113..129], &[0; 16]); // MD5 not confused with RTC.
        assert_eq!(
            u64::from_le_bytes(bytes[129..137].try_into().unwrap()),
            case.rtc
        );
        assert_eq!(&bytes[256..258], &0x4000u16.to_le_bytes());
        assert_eq!(&bytes[264..266], &0x4081u16.to_le_bytes());
        assert_eq!(&bytes[280..282], &0x4000u16.to_le_bytes());
        assert_eq!(&bytes[260..264], &[128, 128, 128, 128]);
        assert_eq!(&bytes[268..272], &[0, 255, 128, 0]);
        assert_eq!(&bytes[276..280], &[0, 255, 128, 0]);
        assert_eq!(&bytes[284..288], &[128, 128, 128, 128]);
    }
    #[test]
    fn rejects_unknown_buttons_and_out_of_range_inputs() {
        assert!(serde_json::from_str::<Button>(r#""strat""#).is_err());
        let case = ReplayCase {
            game_id: "GQSEAF".into(),
            polls: 4,
            rtc: default_rtc(),
            from_save_state: false,
            inputs: vec![PollInput {
                poll: 4,
                duration: 1,
                buttons: vec![Button::A],
                stick: None,
                c_stick: None,
            }],
        };
        assert!(encode_dtm(&case).is_err());
    }
}
