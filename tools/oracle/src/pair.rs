//! One invocation verifies fixtures, replays both engines, and runs named gates.
mod native;
use super::*;
use resonance_content::Required;
#[cfg(test)]
use resonance_content::observe;
use resonance_content::{
    self as content_assets,
    arte::document::Entry as Technique,
    characters::Entry as Character,
    cooking::Recipe,
    ex_skills::Skill,
    items::Entry as Item,
    library::{Library, reject_links},
    menu_data::world_map::Shop,
    resources::{Key, NativeBindings, Resource},
};
use resonance_events::party::Member;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader},
    process::Command as Process,
};

pub(super) fn field_checkpoint(
    checkpoint: &mut resonance_game::Checkpoint,
) -> Result<&mut resonance_game::field::FieldCheckpoint> {
    match checkpoint {
        resonance_game::Checkpoint::Field(field) => Ok(field),
        resonance_game::Checkpoint::World(_) => {
            anyhow::bail!("paired field replay requires a field save")
        }
    }
}

fn replay_captures(spec: &Value) -> Result<Vec<&str>> {
    (spec["version"] == 2).require("paired replay requires the current step format")?;
    let steps = spec["steps"].as_array().context("missing replay steps")?;
    (!steps.is_empty()).require("empty replay")?;
    let mut names = BTreeSet::from(["replay".to_owned(), "recording".to_owned()]);
    steps
        .iter()
        .filter(|step| step["do"] == "capture")
        .map(|step| {
            let name = step["name"]
                .as_str()
                .context("missing replay capture name")?;
            validate_name(name)?;
            names
                .insert(name.to_ascii_lowercase())
                .require("colliding replay output name")?;
            Ok(name)
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    version: u32,
    revision: u8,
    description: String,
    /// Explain the checkpoint and input alignment for this comparison.
    registration: String,
    disc_sha256: String,
    native_save: Fixture,
    native_replay: Fixture,
    dolphin: Dolphin,
    start: Start,
    replay: ReplayCase,
    frames: Vec<Frame>,
    #[serde(default)]
    audio: Vec<Audio>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    path: PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dolphin {
    state: Fixture,
    prefix_sha256: String,
    start_poll: u32,
    version: String,
    binary_sha256: String,
    configs: BTreeMap<String, String>,
    game_settings: BTreeMap<String, String>,
    /// Opt into timestamped video; explicitly register its first frame to a VI.
    #[serde(default)]
    video_first_vi: Option<i64>,
    /// Select a recording explicitly when Dolphin creates multiple files.
    #[serde(default)]
    video_segment: Option<usize>,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    map_id: u32,
    story: i32,
    position: [f32; 3],
    heading: f32,
}
// A gate has one source of truth for its manifest flags, report name,
// mandatory recorded words and comparator. Disabled gates remain null in
// reports. Dynamic requirements (e.g. active list lengths) are checked below.
macro_rules! frame_gates {
    (|$frame:ident, $native:ident, $source:ident, $library:ident, $screen:ident|
     $($(#[$note:meta])* $flag:ident $(| $alt:ident)? => $name:ident
        [$($word:ident),*] = $compare:expr;)+) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Frame {
            name: String,
            native: String,
            dolphin: Option<u32>,
            dolphin_vi: u32,
            $(
                $(#[$note])*
                #[serde(default)]
                $flag: bool,
                $(#[serde(default)] $alt: bool,)?
            )+
            #[serde(default)]
            regions: Vec<[u32; 4]>,
            /// Exclude only the original Figurine Book's DVD transfer notice/bar.
            /// Full images remain diagnostic; source memory must confirm an active notice.
            #[serde(default)]
            disc_loading_overlay: bool,
        }

        impl Frame {
            fn gates(&self, $native: &Value, $source: &Value, $library: &Library)
                -> Result<serde_json::Map<String, Value>>
            {
                let $frame = self;
                let $screen = Screen {
                    menu: &$native["menu"], source: $source, library: $library,
                    synced: $source["ui_clock"].is_u64() && $native["presentation_counter"] == $source["ui_clock"],
                };
                let mut results = serde_json::Map::new();
                $(
                    let result = if self.$flag $(|| self.$alt)? { $compare? } else { Value::Null };
                    results.insert(stringify!($name).to_owned(), result);
                )+
                Ok(results)
            }

            fn required_words(&self, require: impl Fn(&str) -> Result<u64>) -> Result<()> {
                $(
                    frame_gates!(@require require, self.$flag $(|| self.$alt)?, [$($word),*]);
                )+
                Ok(())
            }
        }
    };
    (@require $read:ident, $enabled:expr, []) => {};
    (@require $read:ident, $enabled:expr, [$($name:ident),+]) => {
        if $enabled {
            $($read(stringify!($name))?;)+
        }
    };
}

frame_gates! { |frame, native, source, library, screen|
    save_prompt => save_prompt [] = field_prompt(Prompt::Save, native, source, Some(library));
    action_prompt => action_prompt [] = field_prompt(Prompt::Action, native, source, Some(library));
    skit_prompt => skit_prompt [] = field_prompt(Prompt::Skit, native, source, Some(library));
    /// Popup mode also checks entry, dismissal and settled content and opacity.
    slot_confirmation | slot_popup => slot_confirmation [] =
        slot_confirmation(native, source, frame.slot_popup);
    /// Compare the applied mixer settings with committed field preferences.
    audio_state => audio_settings [] = committed_audio(native, source);
    /// Navigation alone supports recordings predating equipment/save-point observations.
    tech_state | tech_navigation_state => tech [] = screen.tech(frame.tech_state);
    /// The visible paralysis symbol's atlas frame includes menu pauses.
    paralysis_state => paralysis [] = paralysis_state(native, source);
    /// A removed main menu is fully faded.
    main_menu_state => main_menu [main_menu_fade_word, party_menu_first_word, party_menu_display_word] =
        main_menu_state(native, source);
    /// Formation, saved leader, controlled member and script lock.
    party_state => party [] = party_state(native, source, library);
    /// Navigation, current instructions and all three presets.
    strategy_state => strategy [] = screen.strategy();
    /// Navigation, visible entries and their saved metadata.
    synopsis_state => synopsis [] = screen.synopsis();
    /// Start's party display and primary/secondary Status page.
    statistics_state => statistics [] = statistics_state(native, source);
    status_state => status [] = status_state(native, source);
    rename_state => rename [] = rename_state(native, source, library);
    /// Active option panel, draft preferences and live mixer settings.
    customize_state => customize [preferences_audio_word, preferences_voice_word] =
        customize_state(screen, &native["audio_settings"]);
    collection_state => collection [] = screen.collection();
    world_map_state => world_map [] = screen.world_map();
    monster_state => monster [monster_mode_count_word, monster_selection_variant_word, monster_list_scroll_word] =
        preview_state(screen, &native["model_preview"], false);
    manual_state => manual [manual_mode_chapter_word, manual_topic_paragraph_word, manual_fade_word, ui_clock] =
        screen.manual();
    figurine_state => figurine [figurine_mode_row_word, figurine_selection_scroll_word, figurine_scroll_count_word, figurine_model_load_word] =
        preview_state(screen, &native["model_preview"], true);
    ex_state => ex_skills [ui_clock, ex_mode_slot_word, ex_skill_gem_word, ex_compound_scroll_word,
        ex_scroll_character_word, ex_gem_inventory_word, ex_max_inventory_word, ex_compound_count_word,
        party_formation_first_word, party_formation_last_word] = screen.ex();
    unison_state => unison [ui_clock, unison_mode_slot_word, unison_scroll_party_word,
        unison_description_word] = screen.unison();
    equipment_state => equipment [] = screen.equipment();
    /// Shop navigation, baskets, transactions and equipment handoff.
    shop_state => shop [] = shop_state(native, source, library);
    inventory_state => inventory [] = screen.inventory();
    /// Persistent cooking choices, training, inventory and party vitals.
    cooking_state => cooking [] = cooking_state(native, source, library);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Audio {
    name: String,
    registration: String,
    window: audio::Window,
}

#[derive(clap::Args)]
pub(super) struct Options {
    case: PathBuf,
    #[arg(long)]
    disc: PathBuf,
    #[arg(long, default_value = "local/all-assets")]
    cooked: PathBuf,
    #[arg(long)]
    output: PathBuf,
    #[arg(long, default_value = "target/debug/examples/checkpoint_replay")]
    native: PathBuf,
    #[arg(long, default_value = "dolphin-emu")]
    dolphin: String,
    /// Reuse a completed Dolphin capture directory with the same input, state and profile.
    #[arg(long)]
    reference: Option<PathBuf>,
    /// Recompare an existing paired native recording with identical save/replay fixtures.
    #[arg(long)]
    native_reference: Option<PathBuf>,
}
pub(super) fn run(options: &Options) -> Result<()> {
    let bytes = fs::read(reject_links(&options.case)?)?;
    let pair: Pair = serde_json::from_slice(&bytes)?;
    (pair.version == 1
        && pair.revision == 0
        && pair.replay.game_id == "GQSEAF"
        && !pair.description.is_empty()
        && !pair.registration.is_empty()
        && !pair.frames.is_empty())
    .require("invalid paired case")?;
    (!reject_links(&options.output)?.exists()).require("paired output already exists")?;
    (pair.dolphin.video_segment.is_none() || pair.dolphin.video_first_vi.is_some())
        .require("video segment selection requires a first-VI registration")?;
    let base = options.case.parent().unwrap_or(Path::new("."));
    let save = pair.native_save.verify(base)?;
    let replay = pair.native_replay.verify(base)?;
    let state = pair.dolphin.state.verify(base)?;
    let prefix = PathBuf::from(format!("{}.dtm", state.display()));
    check_hash(&prefix, &pair.dolphin.prefix_sha256)?;
    check_hash(&options.disc, &pair.disc_sha256)?;
    let native_spec: Value = read_json(&replay)?;
    let captures = replay_captures(&native_spec)?;
    let source_script = append_dtm(&pair.replay, &fs::read(&prefix)?, pair.dolphin.start_poll)?;
    let input_hash = sha256(&source_script);
    let directory = |path: Option<&Path>| path.map(reject_links).transpose();
    let reference = directory(options.reference.as_deref())?;
    let native_reference = directory(options.native_reference.as_deref())?;
    // A reference is checked before invoking either engine. Compare the very
    // same VI samples afterwards, including popup state from earlier frames.
    let reused = reference
        .as_ref()
        .map(|path| pair.recording(path, &input_hash))
        .transpose()?;
    pair.validate_schedule(&captures)?;
    let root = reject_links(&options.cooked)?;
    let (cooked, library) = native::Cooked::read(&root)?;
    let previous = native_reference
        .as_deref()
        .map(|path| native::Stage::reuse(path, &pair, &captures, &cooked))
        .transpose()?;
    fs::create_dir_all(&options.output)?;
    let output = options.output.canonicalize()?;
    fs::write(output.join("case.json"), &bytes)?;
    let report_path = output.join("report.json");
    fs::write(
        &report_path,
        br#"{"complete":false,"native_complete":false}"#,
    )?;
    fs::write(output.join("input.dtm"), source_script)?;
    let observed = pair.verify_start(&output, &state, &save, &library)?;
    let native_output = output.join("native");
    let stage = if let Some(stage) = previous {
        stage.copy(&native_output)?;
        stage
    } else {
        let renderer = reject_links(&options.native)?;
        let binary = file_hash(&renderer)?;
        run_logged(
            Process::new(&renderer).args([&save, &replay, &native_output, &root]),
            &output.join("native.log"),
        )?;
        check_hash(&renderer, &binary)?;
        native::Stage::inspect(&native_output, binary, &captures)?
    };
    check_hash(&output.join("case.json"), &sha256(&bytes))?;
    check_hash(&save, &pair.native_save.sha256)?;
    check_hash(&replay, &pair.native_replay.sha256)?;
    let native_record: Value = read_json(reject_links(&native_output.join("recording.json"))?)?;
    cooked.verify(&root, &native_record)?;
    pair.verify_native(&native_record, &library, &native_spec, &captures)?;
    let mut report = stage.receipt(&pair, &bytes, &cooked)?;
    report["complete"] = json!(false);
    report["native_reference"] = json!(native_reference);
    report["reference"] = json!(reference);
    fs::write(&report_path, serde_json::to_vec_pretty(&report)?)?;
    let recording = if let Some(verified) = reused {
        verified
    } else {
        pair.capture(options, &state, &output)?;
        pair.recording(&output.join("dolphin"), &input_hash)?
    };
    if let Some(first_vi) = pair.dolphin.video_first_vi {
        pair.extract(
            &output,
            &recording.path,
            &recording.capture,
            reference.as_deref(),
            first_vi,
        )?;
    }
    let frames = pair.compare_frames(&output, &recording, &library, &observed, &native_record)?;
    let audio = pair.compare_audio(&recording.capture, &recording.path, &native_output)?;
    let passed = frames.passed && audio.iter().all(|gate| gate["report"]["passed"] == true);
    // Keep the receipt bound to the exact bytes that passed validation.
    check_hash(
        &recording.path.join("capture.json"),
        &recording.capture_hash,
    )?;
    check_hash(&recording.path.join("memory.jsonl"), &recording.memory_hash)?;
    check_hash(&output.join("input.dtm"), &input_hash)?;
    check_hash(&output.join("case.json"), &sha256(&bytes))?;
    stage.verify(&native_output)?;
    report["complete"] = json!(true);
    report["passed"] = json!(passed);
    report["reference_capture_sha256"] = json!(recording.capture_hash);
    report["reference_memory_sha256"] = json!(recording.memory_hash);
    report["description"] = json!(pair.description);
    report["registration"] = json!(pair.registration);
    report["images"] = Value::Array(frames.images);
    report["states"] = Value::Array(frames.states);
    report["audio"] = Value::Array(audio);
    report["dolphin"] = recording.capture;
    report["native"] = native_record;
    fs::write(&report_path, serde_json::to_vec_pretty(&report)?)?;
    passed.require_with(|| format!("paired oracle gates failed; see {}", report_path.display()))
}

struct Recording {
    path: PathBuf,
    capture: Value,
    capture_hash: String,
    memory: BTreeMap<u32, Value>,
    memory_hash: String,
}

struct FrameReport {
    images: Vec<Value>,
    states: Vec<Value>,
    passed: bool,
}

impl Pair {
    fn verify_start(
        &self,
        output: &Path,
        state: &Path,
        save: &Path,
        library: &Library,
    ) -> Result<Value> {
        let path = output.join("source-state.json");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("state.py");
        run_logged(
            Process::new("python3")
                .arg(script)
                .arg(state)
                .arg("--output")
                .arg(&path),
            &output.join("state.log"),
        )?;
        let observed: Value = read_json(path)?;
        (observed["movie"]["input_count"].as_u64() == Some(u64::from(self.dolphin.start_poll)))
            .require("Dolphin input origin differs from the manifest")?;
        (observed["field"]["map_id"] == self.start.map_id
            && observed["progress"]["story"] == self.start.story)
            .require("paired field/story differs")?;
        let actor = &observed["controlled_actor"];
        verify_pose(&self.start, &actor["position"], &actor["heading_current"])?;
        let mut saved: resonance_formats::save::Save<resonance_game::Checkpoint> =
            resonance_formats::save::decode(&fs::read(save)?)?;
        let saved = serde_json::to_value(field_checkpoint(&mut saved.state)?)?;
        verify_named_start(library, &self.start, &saved)?;
        Ok(observed)
    }

    fn compare_audio(&self, capture: &Value, dolphin: &Path, native: &Path) -> Result<Vec<Value>> {
        if self.audio.is_empty() {
            return Ok(Vec::new());
        }
        let recordings = capture["audio"]["recordings"]
            .as_array()
            .context("missing Dolphin audio evidence")?;
        let mut dsp = recordings.iter().filter_map(|r| {
            let path = r["path"].as_str()?;
            path.ends_with("_dspdump.wav").then_some((path, r))
        });
        let (Some((path, recording)), None) = (dsp.next(), dsp.next()) else {
            anyhow::bail!("expected one finalized DSP recording");
        };
        (recording["finalized"] == true).require("unfinished DSP recording")?;
        let source = dolphin.join(path);
        check_hash(
            &source,
            recording["sha256"]
                .as_str()
                .context("missing DSP recording hash")?,
        )?;
        let actual = native.join("audio.wav");
        self.audio
            .iter()
            .map(|gate| {
                let report = audio::compare(&source, &actual, None, &gate.window)?;
                Ok(json!({"name":gate.name, "registration":gate.registration, "report":report}))
            })
            .collect()
    }

    fn recording(&self, path: &Path, input_hash: &str) -> Result<Recording> {
        let bytes = fs::read(reject_links(&path.join("capture.json"))?)?;
        let capture: Value = serde_json::from_slice(&bytes)?;
        verify_capture(self, &capture, input_hash)?;
        let file = reject_links(&path.join("memory.jsonl"))?;
        let wanted = self
            .frames
            .iter()
            .map(|f| f.dolphin_vi)
            .collect::<BTreeSet<_>>();
        let mut memory = BTreeMap::new();
        let mut popup = Value::Null;
        // A long capture can contain thousands of unregistered memory dumps.
        // Consume them for popup transitions but retain only scheduled VIs.
        let mut reader = BufReader::new(fs::File::open(&file)?);
        let mut digest = Sha256::new();
        let mut line = String::new();
        let mut rows = 0u64;
        while reader.read_line(&mut line)? > 0 {
            digest.update(line.as_bytes());
            let mut value: Value = serde_json::from_str(&line)?;
            line.clear();
            let vi = u32::try_from(value["vi_sample"].as_u64().context("missing VI index")?)?;
            (u64::from(vi) == rows).require("missing or reordered Dolphin VI sample")?;
            rows += 1;
            // Dismissal returns to the slot list before its old message fades.
            // Retain content from observed menu state, never the native output.
            if let Some(screen @ (6 | 13 | 14)) =
                value["save_screen_word"].as_u64().map(|v| v >> 16)
            {
                popup = json!({
                    "kind":match screen { 6 => 1, 13 => 2, _ => 3 },
                    "row":(value["save_selection_word"].as_u64().context("missing slot")? >> 16) & 255,
                    "yes":i32::from((value["save_mode_word"].as_u64().context("missing choice")? >> 8) & 255 == 0),
                });
            }
            if value["save_popup_alpha_word"]
                .as_u64()
                .is_some_and(|v| v >> 24 == 0)
            {
                popup = Value::Null;
            }
            if wanted.contains(&vi) {
                value["save_popup_content"] = popup.clone();
                memory.insert(vi, value);
            }
        }
        let memory_hash = hash_text(digest.finalize().into());
        (capture["memory_watch"]["sha256"] == memory_hash
            && capture["memory_watch"]["vi_samples"] == rows)
            .require_with(|| {
                format!(
                    "Dolphin observation count or hash differs: {}",
                    file.display()
                )
            })?;
        for frame in &self.frames {
            let source = memory
                .get(&frame.dolphin_vi)
                .with_context(|| format!("missing registered VI {}", frame.dolphin_vi))?;
            verify_frame_observations(frame, source)?;
        }
        Ok(Recording {
            path: path.to_owned(),
            capture,
            capture_hash: sha256(&bytes),
            memory,
            memory_hash,
        })
    }
    fn validate_schedule(&self, captures: &[&str]) -> Result<()> {
        let mut names = BTreeSet::new();
        for frame in &self.frames {
            validate_name(&frame.name)?;
            validate_name(&frame.native)?;
            names
                .insert(&frame.name)
                .require("duplicate paired frame name")?;
            (!frame.disc_loading_overlay || frame.figurine_state)
                .require("disc-loading exclusion requires Figurine Book state observations")?;
            frame
                .regions
                .iter()
                .all(|&[x, y, w, h]| {
                    w > 0
                        && h > 0
                        && u64::from(x) + u64::from(w) <= 640
                        && u64::from(y) + u64::from(h) <= 480
                })
                .require("invalid paired image region")?;
            (match self.dolphin.video_first_vi {
                Some(first) => frame.dolphin.is_none() && i64::from(frame.dolphin_vi) >= first,
                None => frame
                    .dolphin
                    .is_some_and(|index| index > 0 && index < self.replay.polls),
            } && frame.dolphin_vi < self.replay.polls
                && captures.contains(&frame.native.as_str()))
            .require_with(|| format!("unbound paired frame {}", frame.name))?;
        }
        names.clear();
        for audio in &self.audio {
            validate_name(&audio.name)?;
            names
                .insert(&audio.name)
                .require("duplicate paired audio name")?;
            (!audio.registration.is_empty())
                .require("audio window needs an origin registration")?;
        }
        Ok(())
    }

    fn verify_native(
        &self,
        native_record: &Value,
        library: &Library,
        spec: &Value,
        captures: &[&str],
    ) -> Result<()> {
        (native_record["output_stage"] == "framebuffer").require(
            "Dolphin frame dumps require native framebuffer captures, before display positioning",
        )?;
        matching_fields(
            native_record,
            &json!({
                "complete":true, "audio_device":false, "keyboard_input":true,
                "unprepared_reads":0, "width":640, "height":480
            }),
        )
        .require("native replay did not meet recording invariants")?;
        (native_record["valid"] == true
            && native_record["completed_steps"].as_u64()
                == spec["steps"].as_array().map(|steps| steps.len() as u64)
            && native_record["captures"].as_array().is_some_and(|actual| {
                actual
                    .iter()
                    .map(|capture| capture["name"].as_str())
                    .eq(captures.iter().copied().map(Some))
            }))
        .require("native recording differs from the pinned replay schedule")?;
        verify_named_start(library, &self.start, &native_record["initial"])
    }

    fn capture(&self, options: &Options, state: &Path, output: &Path) -> Result<()> {
        let mut command = Process::new("python3");
        let movie = output.join("input.dtm");
        let target = output.join("dolphin");
        command.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("capture.py"));
        for (flag, path) in [
            ("--disc", options.disc.as_path()),
            ("--movie", &movie),
            ("--initial-state", state),
            ("--output", &target),
            ("--dolphin", Path::new(&options.dolphin)),
        ] {
            command.arg(flag).arg(path);
        }
        command.arg("--xvfb");
        if self.frames.iter().any(|f| f.synopsis_state) {
            command.arg("--watch-synopsis");
        }
        if let Some(first_vi) = self.dolphin.video_first_vi {
            let last_vi = i64::from(self.frames.iter().map(|f| f.dolphin_vi).max().unwrap());
            let observations = last_vi
                .checked_sub(first_vi.min(0))
                .and_then(|vi| vi.checked_add(1))
                .and_then(|count| u32::try_from(count).ok())
                .context("video observation count exceeds the capture limit")?;
            command
                .arg("--video")
                .arg("--watch-vis")
                .arg(observations.to_string())
                // Long catalogue sweeps need time for lossless capture as well as emulation.
                .arg("--timeout")
                .arg((observations / 15 + 60).max(240).to_string());
        } else {
            let frame = self.frames.iter().filter_map(|f| f.dolphin).max().unwrap();
            command
                .arg("--frame")
                .arg(frame.to_string())
                .args(["--keep-frames", "--watch-state"]);
        }
        run_logged(&mut command, &output.join("capture.log"))
    }

    fn extract(
        &self,
        output: &Path,
        dolphin_output: &Path,
        capture: &Value,
        reference: Option<&Path>,
        first_vi: i64,
    ) -> Result<()> {
        let videos = capture["video"]
            .as_array()
            .context("missing timestamped video")?;
        (videos.len() == 1 || self.dolphin.video_segment.is_some())
            .require("multiple video recordings require explicit segment selection")?;
        let segment = videos
            .get(self.dolphin.video_segment.unwrap_or(0))
            .context("selected video segment is missing")?;
        let video = dolphin_output.join(segment["path"].as_str().context("missing video path")?);
        let hash = segment["sha256"].as_str().context("missing video hash")?;
        check_hash(&video, hash)?;
        let requested: Vec<_> = self.frames.iter().map(|frame| frame.dolphin_vi).collect();
        let target = output.join("video-frames");
        if let Some(cache) = reference
            .and_then(Path::parent)
            .map(|p| p.join("video-frames"))
            && reject_links(&cache.join("frames.json"))?.is_file()
            && super::video::reuse(&cache, &target, hash, first_vi, &requested)?
        {
            return Ok(());
        }
        super::video::run(&video, &target, first_vi, &requested)
    }

    fn compare_frames(
        &self,
        output: &Path,
        recording: &Recording,
        library: &Library,
        observed: &Value,
        native_record: &Value,
    ) -> Result<FrameReport> {
        let mut results = Vec::new();
        let Recording {
            memory,
            capture,
            path: dolphin_output,
            ..
        } = recording;
        let mut states = Vec::new();
        let mut passed = true;
        for frame in &self.frames {
            let source_state = memory
                .get(&frame.dolphin_vi)
                .context("missing registered VI")?;
            let native_state = native_record["captures"]
                .as_array()
                .context("missing native captures")?
                .iter()
                .find(|c| c["name"] == frame.native)
                .context("missing native state")?;
            for (section, location, value) in [
                ("field", "8035a768 10d0", "map_id"),
                ("progress", "8035a578 40", "story"),
            ] {
                let address = u32::from_str_radix(
                    observed[section]["address"]
                        .as_str()
                        .context("missing session address")?,
                    16,
                )?;
                let current = source_state[format!("{section}_address")].as_u64();
                let follows_pointer =
                    capture["memory_watch"]["locations"][location].as_str() == Some(value);
                current
                    .is_some_and(|p| (0x80000000..0x81800000).contains(&p) && p % 4 == 0)
                    .require_with(|| format!("invalid source {section} address"))?;
                (follows_pointer || current == Some(u64::from(address))).require_with(|| {
                    format!("source {section} storage moved; observed words are stale")
                })?;
            }
            let source_field = original_value::<content_assets::field::document::Definition>(
                library,
                observed_word(source_state, "map_id")?,
            )?;
            let location = json!({"native_field":native_state["field"],"dolphin_map":source_state["map_id"],
            "expected_field":source_field,
            "native_story":native_state["story"],"dolphin_story":source_state["story"],
            "passed":native_state["field"] == source_field
                && native_state["story"] == source_state["story"]});
            let presentation: Value =
                read_json(output.join(format!("native/{}.json", frame.native)))?;
            let position_error =
                vector_error(&native_state["position"], source_state, "controlled")?;
            let camera_position_error =
                vector_error(&presentation["camera"]["position"], source_state, "camera")?;
            let camera_target_error = vector_error(
                &presentation["camera"]["target"],
                source_state,
                "camera_target",
            )?;
            let heading_error = ((native_state["heading"]
                .as_f64()
                .context("missing native heading")?
                - observed_float(source_state, "controlled_current_heading_bits")?
                + 180.)
                .rem_euclid(360.)
                - 180.)
                .abs();
            let gates = frame.gates(native_state, source_state, library)?;
            let good = [
                position_error,
                camera_position_error,
                camera_target_error,
                heading_error,
            ]
            .into_iter()
            .all(|error| error <= 0.01)
                && gates
                    .values()
                    .all(|gate| gate.is_null() || gate["passed"] == true)
                && location["passed"] == true;
            passed &= good;
            let mut state = json!({"name":frame.name,"dolphin_vi":frame.dolphin_vi,
            "location":location,
            "position_error":position_error,"camera_position_error":camera_position_error,
            "camera_target_error":camera_target_error,"heading_error":heading_error,
            "tolerance":0.01,"passed":good});
            state.as_object_mut().unwrap().extend(gates);
            states.push(state);
            let source = match frame.dolphin {
                Some(index) => {
                    dolphin_output.join(format!("user/Dump/Frames/framedump_{index}.png"))
                }
                None => output.join(format!("video-frames/vi-{:06}.png", frame.dolphin_vi)),
            };
            let actual = output.join(format!("native/{}.png", frame.native));
            if frame.disc_loading_overlay {
                (source_state["figurine_model_load_word"]
                    .as_u64()
                    .is_some_and(|v| v & 255 == 1)
                    && source_state["figurine_opacity_word"]
                        .as_u64()
                        .is_some_and(|v| v >> 16 & 255 != 0))
                .require("disc-loading exclusion requires a visible source transfer notice")?;
            }
            let regions = std::iter::once(None).chain(frame.regions.iter().copied().map(Some));
            // Authored text at (360,220), 16x20 glyphs, and transfer line at
            // y=244. Include shadows and 448-to-480 presentation scaling.
            let exclusions: &[[u32; 4]] = if frame.disc_loading_overlay {
                &[[359, 235, 145, 24], [358, 258, 260, 7]]
            } else {
                &[]
            };
            let images = Images::open(&reject_links(&source)?, &actual, 8, 0.01)?;
            for (i, region) in regions.enumerate() {
                let name = format!("{}-{i}", frame.name);
                let dir = output.join("images").join(&name);
                let full = images.compare(&dir, region, &[])?;
                let good = if exclusions.is_empty() {
                    full
                } else {
                    images.compare(&dir.join("without-disc-loading"), region, exclusions)?
                };
                passed &= good;
                results.push(json!({"name":name,"passed":good,"full_image_passed":full,
                "excluded_regions":exclusions,
                "exclusion_reason":if exclusions.is_empty() { None } else {
                    Some("Original DVD transfer telemetry; native shows loading text only during actual asset preparation.")
                }}));
            }
        }
        Ok(FrameReport {
            images: results,
            states,
            passed,
        })
    }
}
fn verify_frame_observations(frame: &Frame, source: &Value) -> Result<()> {
    let require = |key: &str| {
        source[key].as_u64().with_context(|| {
            format!(
                "frame {} at VI {} requires source observation {key}",
                frame.name, frame.dolphin_vi
            )
        })
    };
    // Prefix groups describe one recorded structure. Dynamic lengths and
    // controls read through the same accessor, including their diagnostics.
    macro_rules! fields {
        ($prefix:expr; $($name:ident),+ $(,)?) => {{
            let prefix = $prefix;
            $(require(&format!("{prefix}_{}", stringify!($name)))?;)+
        }};
    }
    require("presentation_counter")?;
    if frame.tech_state {
        require("field_control_flags_word")?;
    }
    for (enabled, prefix) in [
        (frame.figurine_state, "figurine"),
        (frame.monster_state, "monster"),
    ] {
        if enabled {
            require("ui_clock")?;
            fields!(prefix; fade_word, opacity_word, yaw_bits, distance_bits,
                animation_time_bits, animation_end_bits, animation_rate_bits);
        }
    }
    frame.required_words(require)?;
    if frame.ex_state {
        if matches!(require("ex_mode_slot_word")? >> 16, 5 | 7) {
            require("ex_counts_confirm_word")?;
        }
        for character in 0..9 {
            fields!(format!("ex_character_{character}"); gems_word, skills_word, compounds_word, recent_compounds_word);
        }
        let (_, member) = ex_member(source)?;
        fields!(format!("ex_character_{member}"); vitals_word, attack_word,
            defense_luck_word, accuracy_evasion_word, intelligence_word);
        ex_compounds(require)?;
    }
    if frame.monster_state && require("monster_mode_count_word")? >> 16 == 1 {
        require("monster_list_selection_word")?;
    }
    for (enabled, kind) in [
        (frame.save_prompt, Prompt::Save),
        (frame.action_prompt, Prompt::Action),
        (frame.skit_prompt, Prompt::Skit),
    ] {
        if enabled {
            kind.read(require)?;
        }
    }
    let tech = frame.tech_state || frame.tech_navigation_state;
    for (enabled, prefix, last) in [
        (tech, "tech", 0x20),
        (frame.equipment_state, "equipment", 0x14),
        (frame.customize_state, "customize", 0x48),
    ] {
        if enabled {
            require("ui_clock")?;
            for offset in (0..=last).step_by(4) {
                require(&format!("{prefix}_menu_{offset:02x}_word"))?;
            }
        }
    }
    if frame.inventory_state {
        require("ui_clock")?;
        fields!("inventory"; menu_00_word, menu_10_word, menu_14_word, menu_18_word,
            menu_1c_word, menu_24_word, menu_28_word, menu_30_word);
        if matches!(require("inventory_menu_14_word")? & 65535, 6..=8) {
            require("inventory_menu_0c_word")?;
        }
    }
    let items = frame.inventory_state || frame.equipment_state;
    if items {
        observed_inventory(source)?;
    }
    if frame.shop_state {
        ShopState::observe(source).with_context(|| {
            format!(
                "frame {} at VI {} requires Shop observations",
                frame.name, frame.dolphin_vi
            )
        })?;
    }
    if items || frame.tech_state {
        for character in 0..9 {
            observed_equipment(source, character)?;
            let prefix = format!("tech_character_{character}");
            if frame.inventory_state || frame.tech_state {
                fields!(&prefix; vitals_word, conditions_word);
            }
            if frame.tech_state {
                for index in 0..11 {
                    require(&format!("{prefix}_learning_{index}_word"))?;
                }
                require(&format!("ex_character_{character}_skills_word"))?;
                fields!(&prefix; shortcuts_0_word, shortcuts_1_word, assists_word, assist_owners_word,
                    known_hi_word, known_lo_word, enabled_hi_word, enabled_lo_word);
            }
        }
    }
    if frame.unison_state {
        if require("unison_mode_slot_word")? >> 16 == 1 {
            require("unison_row_first_word")?;
        }
        unison_choices(require, require("unison_scroll_party_word")?)?;
        for member in 0..9 {
            fields!(format!("tech_character_{member}"); shortcuts_0_word, shortcuts_1_word);
        }
    }
    if tech {
        tech_list(require)?;
    }
    Ok(())
}

fn ex_compounds(read: impl Fn(&str) -> Result<u64>) -> Result<Vec<u32>> {
    let count = read("ex_compound_count_word")? >> 16;
    (count <= 24).require("invalid EX compound list size")?;
    halves(read, "ex_compound_ids", count)
}

// A cursor selects a formation slot. Stat records use the original member
// index even after the player changes formation.
fn ex_member(source: &Value) -> Result<(usize, usize)> {
    let slot = ((observed_word(source, "ex_scroll_character_word")? >> 8) & 255) as usize;
    let original = *formation(source)?
        .get(slot)
        .context("missing source selected EX character")?;
    (1..=9)
        .contains(&original)
        .require("invalid source EX member")?;
    Ok((slot, usize::from(original - 1)))
}

fn verify_capture(pair: &Pair, capture: &Value, input_hash: &str) -> Result<()> {
    (capture["memory_watch"]["locations"]["802c7ee0"] == "controlled_current_heading_bits")
        .require(
            "Dolphin capture is missing the controlled actor's simulation heading at 0x802c7ee0",
        )?;
    (capture["complete"] == true
        && capture["audio"]["muted"] == true
        && capture["audio"]["backend"] == "No Audio Output"
        && capture["timing"]["diagnostic_override"] == false
        && capture["memory_watch"]["complete"] == true
        && capture["memory_watch"]["game_memory_modified"] == false
        && capture["memory_watch"]["vi_samples"]
            .as_u64()
            .is_some_and(|n| pair.frames.iter().all(|f| u64::from(f.dolphin_vi) < n)))
    .require("Dolphin did not meet recording invariants")?;
    (capture["movie_sha256"] == input_hash
        && capture["disc_sha256"] == pair.disc_sha256
        && capture["initial_state_sha256"] == pair.dolphin.state.sha256)
        .require("Dolphin reference input/disc/state differs from the paired fixture")?;
    (capture["dolphin_version"] == pair.dolphin.version
        && capture["dolphin_binary_sha256"] == pair.dolphin.binary_sha256
        && capture["configs"] == serde_json::to_value(&pair.dolphin.configs)?
        && capture["game_settings"] == serde_json::to_value(&pair.dolphin.game_settings)?)
    .require("Dolphin build/profile differs from the paired fixture")
}
// Read related registers together. Explicit suffixes keep wire offsets and
// field names visible while still reporting the full missing observation.
macro_rules! registers {
    ($source:expr, $prefix:literal; $($local:ident = $suffix:literal),+ $(,)?) => {
        $(let $local = observed_word($source, concat!($prefix, "_", $suffix, "_word"))?;)+
    };
}
fn observed_word(source: &Value, key: &str) -> Result<u64> {
    source[key]
        .as_u64()
        .with_context(|| format!("missing {key}"))
}

// Scalar addresses and counters retain their full captured width. Code
// interpreting bytes or halves first checks the width of the packed register.
fn words(source: &Value, panel: &'static str) -> impl Fn(&str) -> Result<u32> + Copy {
    move |key| {
        let value = observed_word(source, key)
            .with_context(|| format!("missing {panel} observation {key}"))?;
        u32::try_from(value).with_context(|| format!("invalid {panel} observation {key}"))
    }
}

fn block(source: &Value, prefix: &str, count: usize) -> Result<Vec<u8>> {
    let word = words(source, "register block");
    let mut bytes = Vec::with_capacity(count * 4);
    for index in 0..count {
        bytes.extend(word(&format!("{prefix}_{index}_word"))?.to_be_bytes());
    }
    Ok(bytes)
}

fn projection(actual: &Value, expected: &Value) -> Value {
    expected
        .as_object()
        .unwrap()
        .keys()
        .map(|key| (key.clone(), actual[key].clone()))
        .collect()
}

fn label(words: impl IntoIterator<Item = u32>) -> Result<String> {
    let bytes = words
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .take_while(|&b| b != 0)
        .collect();
    Ok(String::from_utf8(bytes)?)
}

// Observations are taken after drawing advances the native row-scroll pose.
fn drawn(scroll: &Value, steps: i64, label: &str) -> Result<i64> {
    let value = scroll
        .as_i64()
        .with_context(|| format!("missing {label} scroll"))?;
    Ok((value + value.signum()) % steps)
}

fn matching_fields(actual: &Value, expected: &Value) -> bool {
    expected
        .as_object()
        .unwrap()
        .iter()
        .all(|(key, value)| actual[key] == *value)
}

// JSON writers differ on integer-valued floats (0 versus 0.0).
fn same_values(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_values(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, a)| b.get(k).is_some_and(|b| same_values(a, b)))
        }
        _ => a == b,
    }
}

fn committed_audio(native: &Value, source: &Value) -> Result<Value> {
    let expected = audio_settings(source)?;
    let actual = &native["audio_settings"];
    Ok(json!({"expected":expected,"actual":actual,"passed":same_values(actual,&expected)}))
}

fn paralysis_state(native: &Value, source: &Value) -> Result<Value> {
    let uv = observed_word(source, "field_symbol_uv_word")
        .context("missing paralysis atlas observation")?;
    let frame = match uv {
        0x8910b81f => 0,
        0x8900b80f => 1,
        _ => anyhow::bail!("unexpected paralysis atlas rectangle {uv:08x}"),
    };
    let actual = &native["paralysis"]["frame"];
    Ok(json!({"passed":actual == frame,"native":actual,"source":frame}))
}

fn main_menu_state(native: &Value, source: &Value) -> Result<Value> {
    let fade = observed_word(source, "main_menu_fade_word")? >> 24;
    let mut expected = json!({"fade":fade});
    let menu = native.get("menu").context("missing menu observation")?;
    let fade = if menu.is_null() {
        255
    } else {
        observed_word(&menu["ui"], "menu::main_state::fade")?
    };
    let mut actual = json!({"fade":fade});
    if matches!(
        menu["page"].as_str(),
        Some("Main" | "Party" | "System" | "Character")
    ) {
        expected["first"] = json!(observed_word(source, "party_menu_first_word")? >> 16);
        expected["character"] = json!(observed_word(source, "party_menu_display_word")? >> 24);
        actual["first"] = menu["ui"]["menu::main_state::first"].clone();
        actual["character"] = menu["character"].clone();
    }
    Ok(json!({"passed":actual == expected,"native":actual,"source":expected}))
}

fn formation(source: &Value) -> Result<Vec<u8>> {
    registers!(source, "party_formation"; first = "first", last = "last");
    Ok([first, last]
        .into_iter()
        .flat_map(|word| (word as u32).to_be_bytes())
        .filter(|&id| id != 0)
        .collect())
}

fn party_state(native: &Value, source: &Value, library: &Library) -> Result<Value> {
    registers!(source, "party"; leaders = "leaders", restrictions = "restrictions");
    let formation = formation(source)?
        .into_iter()
        .map(|id| library.native_key::<Character>(id.into()))
        .collect::<Result<Vec<_>>>()?;
    let expected = json!({"formation":formation,
        "field_leader":original_value::<Character>(library,((leaders>>8)&255)+1)?,
        "leader_locked":restrictions & 0x0008_0000 != 0});
    let controlled_owner =
        library.native_key::<Character>((((leaders >> 16) & 255) + 1).try_into()?)?;
    let controlled = library
        .catalogue::<Character>()?
        .get(&controlled_owner)?
        .native_actor_slot
        .context("original controlled character has no declared native actor slot")?;
    Ok(json!({"expected":expected,"actual":native["party"],
        "expected_controlled_actor":controlled,"actual_controlled_actor":native["controlled_actor"],
        "passed":native["party"]==expected && native["controlled_actor"]==controlled}))
}

fn statistics_state(native: &Value, source: &Value) -> Result<Value> {
    let menu = &native["menu"];
    let (word, key) = match menu["page"].as_str() {
        Some("Status" | "Titles") => ("status_menu_page_word", "menu::status_state::details"),
        _ => ("party_menu_display_word", "menu::main_state::statistics"),
    };
    let expected = i32::from(observed_word(source, word)? & 0xff00 != 0);
    let actual = &menu["ui"][key];
    Ok(json!({"expected":expected,"actual":actual,"passed":actual == expected}))
}

fn status_state(native: &Value, source: &Value) -> Result<Value> {
    registers!(source,"status_menu"; selection="00", transition="50", portrait="60", page="page", row="08");
    let previous = (portrait >> 16) as u16 as i16;
    let expected = json!({
        "menu::status_state::details":i32::from(page & 0xff00 != 0),
        "menu::status_state::focus":i32::from(selection & 255 != 0),
        "menu::status_state::row":row >> 24,
        "menu::status_state::fade":transition >> 24,
        "menu::status_state::closing":i32::from(matches!((transition >> 16) & 255, 2 | 4)),
        "menu::status_state::previous":previous.max(-1),
        "menu::status_state::portrait_fade":(portrait >> 8) & 255,
        "menu::status_state::title_opacity":(transition >> 8) & 255,
        "menu::status_state::title_closing":i32::from(transition & 255 == 6)
    });
    let actual = projection(&native["menu"]["ui"], &expected);
    let page = if selection & 0xff00 == 0 {
        "Status"
    } else {
        "Titles"
    };
    let passed = actual == expected
        && native["menu"]["page"] == page
        && native["menu"]["character"] == (selection >> 16) & 255
        && native["presentation_counter"] == observed_word(source, "ui_clock")?;
    Ok(json!({"expected":expected,"actual":actual,"passed":passed}))
}

fn audio_settings(source: &Value) -> Result<Value> {
    let word = words(source, "committed audio preferences");
    let committed = word("preferences_audio_word")?.to_be_bytes();
    let voice = word("preferences_voice_word")? >> 24;
    Ok(json!({"stereo":committed[1] & 2 != 0,
        "levels":[committed[2], committed[3], if committed[1] & 64 != 0 { voice } else { 0 }]}))
}

fn customize_state(screen: Screen<'_>, mixer: &Value) -> Result<Value> {
    use resonance_content::input::{Keymap, StandardAction};
    let source = screen.source;
    let word = words(source, "Customize");
    let mut bytes = Vec::with_capacity(0x4c);
    for offset in (0..0x4c).step_by(4) {
        let key = format!("customize_menu_{offset:02x}_word");
        bytes.extend(word(&key)?.to_be_bytes());
    }
    let signed = |at| i16::from_be_bytes([bytes[at], bytes[at + 1]]);
    let enabled = |mask| bytes[0x21] & mask != 0;
    let focus = ["Options", "Colors", "Volume", "Position", "Controls"]
        .get(usize::from(bytes[2]))
        .context("unknown source Customize panel")?;
    let mut audio = audio_settings(source)?;
    audio["levels"][0] = json!(bytes[0x22]);
    // The source assigns a combat action to each controller button. Compare
    // the corresponding bindings in the player's physical keymap.
    let defaults = Keymap::default();
    let mut controls = [None; StandardAction::BATTLE.len()];
    for (button, &action) in StandardAction::BATTLE.into_iter().zip(&bytes[0x28..0x2f]) {
        let slot = controls
            .get_mut(usize::from(action))
            .context("invalid source control")?;
        slot.replace(defaults.get(button))
            .is_none()
            .require("duplicate source control")?;
    }
    let expected = json!({
        "row":bytes[0], "defaults":i32::from(bytes[1] != 0), "panel":focus,
        "component":bytes[3], "group":bytes[4], "channel":bytes[5],
        "button":bytes[7], "first":signed(8),
        "scroll":signed(0x0a), "color_scroll":bytes[6] as i8,
        "preview_wait":bytes[0x0c], "preview_shown":bytes[0x0d],
        "fade":bytes[0x18], "closing":i32::from(bytes[0x19] == 4),
        "audio":audio,
        "draft":{
            "message_speed":bytes[0x20], "battle_rank":bytes[0x2f],
            "window":bytes[0x27] >> 4 & 3, "background":bytes[0x27] & 15,
            "battle_voiceover":enabled(128), "event_voiceover":enabled(64),
            "skit_notifications":enabled(32), "movie_subtitles":enabled(16),
            "battle_auto_zoom":enabled(8), "rumble":enabled(4), "stereo":enabled(2),
            "controls":controls,
            "volumes":{"music":bytes[0x22], "effects":bytes[0x23], "voice":bytes[0x24],
                "battle_effects":bytes[0x25], "battle_voice":bytes[0x26]},
            "colors":{"menu":bytes[0x30..0x34], "dialogue":bytes[0x34..0x38],
                "choice":bytes[0x38..0x3c], "popup":bytes[0x3c..0x40],
                "shade_top":bytes[0x40..0x44], "shade_bottom":bytes[0x44..0x48],
                "selection":bytes[0x48..0x4c]}
        }
    });
    let mut actual = projection(&screen.slots("menu::customize_state::")?, &expected);
    // The controller uses option IDs for open editors. The original Position
    // panel has no counterpart in the script and must remain a mismatch.
    actual["panel"] = match actual["panel"].as_i64() {
        Some(0) => json!("Options"),
        Some(4) => json!("Colors"),
        Some(5) => json!("Volume"),
        Some(6) => json!("Controls"),
        other => json!(other),
    };
    let draft = &screen.menu["customize"];
    let keymap: Keymap = serde_json::from_value(draft["keymap"].clone())
        .context("missing or invalid Customize keymap")?;
    // Host-only controls and graphics preferences have no source observation.
    actual["draft"] = projection(draft, &expected["draft"]);
    actual["draft"]["controls"] = json!(StandardAction::BATTLE.map(|action| keymap.get(action)));
    for (key, steps) in [("scroll", 5), ("color_scroll", 20)] {
        actual[key] = json!(drawn(&actual[key], steps, "Customize")?);
    }
    if actual["closing"] == 1 && actual["fade"] == 255 {
        actual["closing"] = json!(0);
    }
    actual["audio"] = mixer.clone();
    let passed =
        screen.synced && screen.menu["page"] == "Customize" && same_values(&actual, &expected);
    Ok(json!({"expected":expected,"actual":actual,"clock_matched":screen.synced,"passed":passed}))
}

fn rename_state(native: &Value, source: &Value, library: &Library) -> Result<Value> {
    let word = words(source, "Rename");
    let mut names = BTreeMap::new();
    for i in 0..9 {
        let bytes = block(source, &format!("character_{i}_name"), 4)?;
        let name = String::from_utf8(bytes.into_iter().take_while(|&b| b != 0).collect())?;
        names.insert(library.native_key::<Character>(i + 1)?, name);
    }
    // The fully transparent handoff frame has no interactive editor.
    let active = (word("status_menu_5c_word")? & 255 != 0
        || word("inventory_menu_1c_word")? >> 16 == 1006)
        && word("rename_menu_1c_word")? >> 24 != 255;
    let mut expected =
        json!({"active":active,"names":names,"gems":word("ex_max_inventory_word")? & 255});
    let menu = &native["menu"];
    let mut actual = json!({
        "active":menu["page"] == "Rename"
            && !(menu["rename"]["closing"] == true && menu["rename"]["fade"] == 255),
        "names":menu["names"],"gems":menu["rename_gems"]});
    if active {
        let selection = word("rename_menu_00_word")?;
        let keyboard = word("rename_menu_04_word")?;
        let command = word("rename_menu_08_word")?;
        let transition = word("rename_menu_1c_word")?;
        let text = (0xc..=0x18)
            .step_by(4)
            .map(|offset| word(&format!("rename_menu_{offset:02x}_word")))
            .collect::<Result<Vec<_>>>()?;
        expected["editor"] = json!({"focus":match selection >> 16 {0=>"Name",1=>"Keyboard",2=>"Commands",_=>anyhow::bail!("unknown name editor focus")},
            "position":selection & 65535,"column":keyboard >> 16,"row":keyboard & 65535,
            "character":((command >> 8) & 255).checked_sub(1).context("missing name target")?,
            "fade":transition >> 24,"closing":(transition >> 16) & 255 == 4,
            "value":label(text)?});
        // The source retains an unused command index across editor openings.
        if selection >> 16 == 2 {
            expected["editor"]["command"] = (command >> 16).into();
        }
        actual["editor"] = projection(&menu["rename"], &expected["editor"]);
    }
    Ok(json!({"passed":expected == actual,"expected":expected,"actual":actual}))
}

// Every synchronized panel compares only the recorded fields. Additional
// checks (such as a character, a list, or an inventory) are recorded at the
// point where they affect the verdict.
#[derive(Clone, Copy)]
struct Screen<'a> {
    menu: &'a Value,
    source: &'a Value,
    library: &'a Library,
    synced: bool,
}
struct Comparison {
    report: Value,
    passed: bool,
}
impl Comparison {
    fn pair(&mut self, key: &str, expected: impl serde::Serialize, actual: &Value) {
        let expected = json!(expected);
        self.passed &= &expected == actual;
        self.report[key] = json!({"expected":expected,"actual":actual});
    }
    // A controller may publish movement without publishing animated poses.
    // Report the cursor result separately and fail the complete gate if even
    // one requested observation is absent, including an empty description.
    fn pose(&mut self, actual: &Value, expected: Value) -> Result<()> {
        self.report["navigation_matched"] = json!(self.passed);
        for (name, value) in expected.as_object().unwrap() {
            match actual.get(name) {
                Some(slot) if name == "scroll" => {
                    self.pair(name, value, &json!(drawn(slot, 5, "menu")?))
                }
                Some(slot) => self.pair(name, value, slot),
                None => {
                    self.passed = false;
                    self.report["unobserved"][name] = value.clone();
                }
            }
        }
        Ok(())
    }
    fn finish(mut self) -> Value {
        self.report["passed"] = json!(self.passed);
        self.report
    }
}
impl Screen<'_> {
    fn check(&self, page: &str, expected: Value, actual: &Value) -> Comparison {
        Comparison {
            passed: self.synced && self.menu["page"] == page && matching_fields(actual, &expected),
            report: json!({"expected":expected,"actual":actual,"clock_matched":self.synced,"page":self.menu["page"]}),
        }
    }

    fn members(&self, view: MemberView, result: &mut Comparison) -> Result<()> {
        let key = if matches!(view, MemberView::Equipment) {
            "equipment"
        } else {
            "members"
        };
        result.report[key] = json!(check_members(
            view,
            &self.menu["party"],
            self.source,
            self.library,
            &mut result.passed
        )?);
        Ok(())
    }

    // Controller snapshots expose the stock script's scalar slots by qualified
    // name, independently of the gameplay choices recorded for every member.
    fn slots(self, prefix: &str) -> Result<Value> {
        let ui = self.menu["ui"]
            .as_object()
            .context("missing menu script observation")?;
        Ok(ui
            .iter()
            .filter_map(|(name, value)| {
                Some((name.strip_prefix(prefix)?.to_owned(), value.clone()))
            })
            .collect())
    }

    fn item_handle(self, packed: u64) -> Result<u16> {
        let Some(key) = optional_original::<Item>(self.library, packed)? else {
            return Ok(0);
        };
        content_assets::menu_data::ui_handle(self.library.catalogue()?.resolve(&key)?)
    }

    fn strategy(self) -> Result<Value> {
        let menu = self.menu;
        let word = words(self.source, "Strategy");
        let fg = word("strategy_focus_group_word")?;
        let op = word("strategy_option_preset_word")?;
        let panel = (fg >> 16) as usize;
        // The script places Rename after all three preset editors.
        let focus = [0, 1, 2, 3, 7, 4, 5, 6]
            .get(panel)
            .context("unknown Strategy focus")?;
        let transition = word("strategy_page_transition_word")?;
        let position = word("strategy_first_scroll_word")?;
        let mut expected = json!({
            "focus":focus,"first":position >> 16, "scroll":position as i16,
            "character":(word("strategy_character_word")? >> 16) & 255,
            "fade":transition >> 24, "preset_opacity":(transition >> 8) & 255,
            "rename_opacity":word("strategy_rename_opacity_word")? >> 24,
            "description_fade":word("strategy_description_fade_word")? >> 24,
            "previous":-1
        });
        let previous = word("strategy_description_previous_word")?;
        if previous != 0 {
            for (group, count) in [9, 9, 7].into_iter().enumerate() {
                let base = word(&format!("strategy_description_group_{group}_word"))?;
                if let Some(offset) = previous.checked_sub(base)
                    && offset < count * 16
                    && offset.is_multiple_of(16)
                {
                    expected["previous_group"] = json!(group);
                    expected["previous"] = json!(offset / 16);
                }
            }
            expected
                .get("previous_group")
                .context("unknown Strategy description")?;
        }
        if matches!(panel, 1 | 2 | 6 | 7) {
            expected["group"] = json!(fg & 65535);
        }
        if matches!(panel, 2 | 7) {
            expected["option"] = json!(op >> 16);
        }
        if panel >= 3 {
            expected["preset"] = json!(op & 65535);
        }
        let mut actual = self.slots("menu::strategy_state::view.")?;
        actual["scroll"] = json!(drawn(&actual["scroll"], 10, "Strategy")?);
        if panel == 4 || actual["rename_opacity"] != 0 || expected["rename_opacity"] != 0 {
            let cell = word("strategy_rename_cell_word")?;
            expected["column"] = json!(cell >> 16);
            expected["row"] = json!(cell & 65535);
            expected["position"] = json!(word("strategy_rename_position_word")? >> 16);
            expected["name"] = json!(label([
                word("strategy_rename_text_first_word")?,
                word("strategy_rename_text_last_word")?,
            ])?);
            actual["name"] = menu["strategy_name"].clone();
        }
        let mut result = self.check("Strategy", expected, &actual);
        let presets = menu["strategy_presets"]
            .as_array()
            .context("missing Strategy presets")?;
        (presets.len() == 3).require("expected three Strategy presets")?;
        for (index, preset) in presets.iter().enumerate() {
            let prefix = format!("strategy_preset_{index}");
            result.pair(
                &format!("{prefix}_name"),
                label([
                    word(&format!("{prefix}_name_0_word"))?,
                    word(&format!("{prefix}_name_1_word"))?,
                ])?,
                &preset["name"],
            );
        }
        // The original stores nine playable characters. The script catalogue
        // also names other actors, including Noishe, who have no reference row.
        for row in 0..9 {
            let member = observed_member(&menu["party"], row, self.library)?;
            let key = member.character.as_str();
            let settings = |prefix: &str| -> Result<_> {
                let [a, b, c, _] = word(&format!("{prefix}_character_{row}_word"))?.to_be_bytes();
                Ok([a, b, c])
            };
            result.pair(key, settings("strategy")?, &json!(member.strategy));
            for (index, preset) in presets.iter().enumerate() {
                let prefix = format!("strategy_preset_{index}");
                result.pair(
                    &format!("{prefix}/{key}"),
                    settings(&prefix)?,
                    &preset["members"][key],
                );
            }
        }
        Ok(result.finish())
    }

    fn item_caption(self, description: u64) -> Result<i32> {
        let caption = (description >> 16) as i16;
        // The script reserves -1 for no caption. Categories start at -2.
        Ok(if caption <= 0 {
            i32::from(caption) - 1
        } else {
            i32::from(self.item_handle(description >> 16)?)
        })
    }

    fn collection(self) -> Result<Value> {
        registers!(self.source, "collection"; selection="selection", mode="mode",
            page="fade", position="scroll", description="description");
        let expected = json!({
            "category":selection >> 24,"row":selection & 65535,
            "first":position >> 16,"categories":i32::from(mode & 65535 == 0),
            "slide.fade":page >> 24, "slide.closing":i32::from((page >> 16)&255==4),
            "description_previous":self.item_caption(description)?, "description_fade":(description >> 8) & 255,
            "scroll":position as i16
        });
        let mut actual = self.slots("menu::collection_state::view.")?;
        actual["scroll"] = json!(drawn(&actual["scroll"], 5, "collection")?);
        let mut result = self.check("Collection", expected, &actual);
        result.report["count"] = json!(mode >> 16);
        Ok(result.finish())
    }

    fn world_map(self) -> Result<Value> {
        registers!(self.source,"world_map"; mode="mode", selection="selection", scroll="scroll",
            fade="fade", description="description", item_scroll="item_scroll", count="count");
        (mode >> 16 <= 2).require("invalid map focus")?;
        let expected = json!({"view.focus":mode >> 16, "world":(mode>>8)&255,
            "view.locations.row":selection >> 16,"view.shops.row":selection & 65535,
            "view.items.row":scroll >> 16,"view.locations.first":scroll & 65535,
            "view.items.first":item_scroll & 65535,
            "view.slide.fade":fade >> 24,"view.slide.closing":i32::from((fade >> 16) & 255 == 4),
            "view.shops_opacity":(fade >> 8) & 255,"view.items_opacity":fade & 255,
            "view.description_previous":self.item_handle(description>>16)?,"view.description_fade":(description >> 8) & 255
        });
        let actual = self.slots("menu::world_map_state::")?;
        let mut result = self.check("WorldMap", expected, &actual);
        for (key, word) in [
            ("view.locations.scroll", item_scroll),
            ("view.items.scroll", count),
        ] {
            result.pair(
                key,
                (word >> 16) as u16 as i16,
                &json!(drawn(&actual[key], 5, "map")?),
            );
        }
        result.report["count"] = json!(count & 65535);
        Ok(result.finish())
    }

    fn synopsis(self) -> Result<Value> {
        let word = words(self.source, "Synopsis");
        let frequency = u64::from(word("synopsis_bus_clock")? / 4);
        (frequency != 0).require("invalid source calendar clock")?;
        let mut records = BTreeMap::new();
        for id in 0..200 {
            let [value, extra, level, _] =
                word(&format!("synopsis_{id}_record_word"))?.to_be_bytes();
            if value != 0 {
                let ticks = u64::from(word(&format!("synopsis_{id}_time_hi_word"))?) << 32
                    | u64::from(word(&format!("synopsis_{id}_time_lo_word"))?);
                records.insert(
                    id.to_string(),
                    json!({"value":value,"extra":extra,"level":level,
                "recorded_at":inventory_fixture::SYNOPSIS_EPOCH + ticks / frequency}),
                );
            }
        }

        let actual_records: BTreeMap<_, _> = self.menu["synopsis_records"]
            .as_object()
            .context("missing native Synopsis records")?
            .iter()
            .filter(|(_, r)| r["value"] != 0)
            .map(|(id, r)| {
                (
                    id,
                    json!({"value":r["value"],"extra":r["extra"],
            "level":r["level"],"recorded_at":r["recorded_at"]}),
                )
            })
            .collect();
        let position = word("synopsis_row_first_word")?;
        let mode = word("synopsis_reading_count_word")?;
        let count = (mode & 65535) as usize;
        (count <= 200 && mode >> 16 <= 1).require("invalid source Synopsis navigation")?;
        let ids = halves(word, "synopsis_ids", count as u64)?;
        let motion = word("synopsis_scroll_word")?;
        let fade = word("synopsis_fade_word")?;
        let expected = json!({"row":position >> 16,"first":position & 65535,"reading":mode >> 16,
        "list_scroll":((motion >> 16) as u16) as i16,"text_scroll":motion as i16,
        "opacity":(fade >> 8) & 255,"fade":fade >> 24});
        let mut actual = self.slots("menu::synopsis_state::view.")?;
        for key in ["list_scroll", "text_scroll"] {
            actual[key] = json!(drawn(&actual[key], 5, key)?);
        }
        let mut result = self.check("Synopsis", expected, &actual);
        result.pair("ids", ids, &self.menu["synopsis_ids"]);
        result.pair("records", records, &json!(actual_records));
        Ok(result.finish())
    }

    fn manual(self) -> Result<Value> {
        registers!(self.source, "manual"; mode = "mode_chapter", topic = "topic_paragraph", fade = "fade");
        let expected = json!({
            "reading":i32::from(mode >> 16 == 1), "chapter":mode & 65535,
            "topic":topic >> 16,"paragraph":topic & 65535,
            "slide.fade":fade >> 24,"slide.closing":i32::from((fade >> 16) & 255 == 4)});
        let actual = self.slots("menu::manual_state::view.")?;
        Ok(self.check("Manual", expected, &actual).finish())
    }
}

fn preview_state(screen: Screen<'_>, preview: &Value, figurine: bool) -> Result<Value> {
    let (prefix, page) = if figurine {
        ("figurine", "Figurines")
    } else {
        ("monster", "Monsters")
    };
    let (source, menu) = (screen.source, screen.menu);
    let read = words(source, "catalogue");
    let word = |name: &str| read(&format!("{prefix}_{name}_word"));
    let float = |name: &str| observed_float(source, &format!("{prefix}_{name}_bits"));
    let sample = float("animation_time")? * 2.;
    let duration = float("animation_end")? * 2.;
    let rate = float("animation_rate")? * 2.;
    let fade = word("fade")?;
    let opacity = (word("opacity")? >> 16) & 255;
    let mut expected = json!({
        "slide.fade":fade >> 24, "slide.closing":i32::from((fade >> 16) & 255 == 4),
        "opacity":opacity,
    });
    let party = &menu["party"];
    let (count, entries, scroll, listing, mode) = if figurine {
        let mode = word("mode_row")?;
        let position = word("scroll_count")?;
        expected["row"] = json!(mode & 65535);
        expected["first"] = json!(word("selection_scroll")? & 65535);
        let entries = party["figurines"].as_array().map(Vec::len);
        (
            position & 65535,
            entries,
            (position >> 16) as i16,
            true,
            mode >> 16,
        )
    } else {
        let mode = word("mode_count")?;
        let selection = word("selection_variant")?;
        let listing = mode >> 16 == 1;
        let position = word("list_scroll")?;
        expected["row"] = json!(selection >> 24);
        expected["variant"] = json!((selection >> 16) & 255);
        if listing {
            expected["cursor"] = json!(word("list_selection")? & 65535);
            expected["first"] = json!(position >> 16);
        }
        let entries = party["monsters"].as_object().map(|records| records.len());
        (mode & 65535, entries, position as i16, listing, mode >> 16)
    };
    expected["listing"] = json!(i32::from(listing));
    expected["count"] = json!(count);
    let actual = screen.slots("menu::book_state::view.")?;
    let mut result = screen.check(page, expected, &actual);
    result.report["source_mode"] = json!(mode);
    result.passed &= mode == 0 || !figurine && mode == 1;
    result.pair("entries", count, &json!(entries));
    if listing {
        result.pair(
            "scroll",
            scroll,
            &json!(drawn(&actual["scroll"], 5, prefix)?),
        );
    } else {
        result.pair("scroll", scroll, &actual["scroll"]);
    }
    if figurine {
        let id = original_value::<content_assets::figurine::Figurine>(
            screen.library,
            u64::from(word("model_load")? >> 16),
        )?;
        result.pair("selected", json!({"figurine":id}), &menu["preview"]);
    }
    // A missing startup flag or a visible model marked dormant must never
    // waive the animation comparison. Books can open before the first sample.
    let started = actual["started"] == 1;
    if !started {
        result.passed &= actual["started"] == 0 && opacity == 0 && (count == 0 || fade >> 24 != 0);
    }
    result.report["preview"] = preview.clone();
    result.report["expected_sample"] = json!(sample);
    result.report["expected_duration"] = json!(duration);
    result.report["expected_rate"] = json!(rate);
    // Script slots store raw f32 bits. Check the camera before a monster
    // starts, and the renderer's submitted camera for both active books.
    for axis in ["yaw", "distance"] {
        let target = float(axis)?;
        result.report["camera"][axis]["expected"] = json!(target);
        if !figurine || started {
            let camera = actual[axis]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .map(|bits| f64::from(f32::from_bits(bits as u32)));
            result.report["camera"][axis]["script"] = json!(camera);
            result.passed &= camera.is_some_and(|v| (v - target).abs() < 0.01);
        }
        if started {
            result.passed &= preview[axis]
                .as_f64()
                .is_some_and(|v| (v - target).abs() < 0.01);
        }
    }
    if started {
        use resonance_game::menu::preview::PreviewId;
        let model = match serde_json::from_value(menu["preview"].clone())? {
            PreviewId::Monster(key) => &screen.library.entry(&key)?.preview,
            PreviewId::Figurine(key) => &screen.library.entry(&key)?.preview,
        };
        result.pair("document", model.entry_path(), &preview["document"]);
        let parts = &screen.library.entry(model)?.parts;
        result.report["expected_parts"] = parts
            .iter()
            .map(|p| json!({"mesh":p.scene.mesh, "animation_slot":p.animation}))
            .collect();
        result.passed &= preview["status"] == "Ready"
            && menu["preview"][prefix].is_string()
            && preview["requested_id"] == menu["preview"]
            && preview["retained_id"] == menu["preview"]
            && preview["opacity"] == opacity
            && preview["page_fade"] == fade >> 24
            && rate == 1.
            && preview_clocks_match(preview, parts, sample, duration);
    }
    Ok(result.finish())
}

fn preview_clocks_match(
    preview: &Value,
    model: &[content_assets::model_preview::PreviewPart],
    sample: f64,
    duration: f64,
) -> bool {
    let Some(parts) = preview["parts"].as_array() else {
        return false;
    };
    // Match the declared meshes and slots first. An omitted or unprepared
    // animated part cannot disappear from the clock comparison.
    parts.len() == model.len()
        && model.iter().any(|part| part.animation.is_some())
        && parts.iter().zip(model).all(|(part, spec)| {
            part["ready"] == true
                && part["mesh"] == spec.scene.mesh
                && part.get("animation_slot") == Some(&json!(spec.animation))
                && if spec.animation.is_some() {
                    part["animation_duration_ticks"].as_f64() == Some(duration)
                        && part["animation_sample_ticks"]
                            .as_f64()
                            .is_some_and(|v| (v - sample).abs() < 0.01)
                } else {
                    part["animation_duration_ticks"].is_null()
                        && part["animation_sample_ticks"].is_null()
                }
        })
}

fn compound_keys(
    library: &Library,
    owner: &content_assets::characters::Key,
    ids: impl IntoIterator<Item = u32>,
) -> Result<Vec<content_assets::ex_skills::Key>> {
    let bindings = library
        .document::<BTreeMap<content_assets::characters::Key, NativeBindings<Skill>>>(
            "bindings/compound-ex-skills.jsonc",
        )?;
    let bindings = bindings
        .get(owner)
        .context("missing original compound EX owner")?;
    ids.into_iter()
        .map(|id| Ok(bindings.target(id)?.clone()))
        .collect()
}

fn original_value<T: Resource>(library: &Library, original: u64) -> Result<Value> {
    Ok(serde_json::to_value(
        library.native_key::<T>(original.try_into()?)?,
    )?)
}
fn optional_original<T: Resource>(library: &Library, original: u64) -> Result<Option<Key<T>>> {
    if original == 0 {
        Ok(None)
    } else {
        Ok(Some(library.native_key::<T>(original.try_into()?)?))
    }
}
fn observed_member(party: &Value, original_index: usize, library: &Library) -> Result<Member> {
    let key = library.native_key::<Character>(u32::try_from(original_index)? + 1)?;
    let members = party["members"]
        .as_array()
        .context("missing persistent members")?;
    let mut matching = members
        .iter()
        .filter(|member| member["character"] == key.as_str());
    let member = matching
        .next()
        .with_context(|| format!("missing original member {key}"))?;
    matching
        .next()
        .is_none()
        .require_with(|| format!("duplicate persistent member {key}"))?;
    serde_json::from_value(member.clone())
        .with_context(|| format!("invalid persistent member {key}"))
}
fn named_inventory(counts: BTreeMap<u32, u8>, library: &Library) -> Result<Value> {
    Ok(serde_json::to_value(
        counts
            .into_iter()
            .map(|(id, count)| Ok((library.native_key::<Item>(id)?, count)))
            .collect::<Result<BTreeMap<_, _>>>()?,
    )?)
}
fn named_equipment(
    source: &Value,
    character: usize,
    library: &Library,
) -> Result<Vec<Option<content_assets::items::Key>>> {
    observed_equipment(source, character)?
        .into_iter()
        .map(|id| optional_original(library, id))
        .collect()
}
fn technique_description(library: &Library, packed: u64) -> Result<Value> {
    if packed >> 16 == 0 {
        return Ok(Value::Null);
    }
    Ok(
        json!({"technique":original_value::<Technique>(library,packed>>16)?,
        "character":original_value::<Character>(library,(packed & 65535)+1)?}),
    )
}

fn unpack(word: u64) -> [u64; 4] {
    [24, 16, 8, 0].map(|shift| (word >> shift) & 255)
}

// Consecutive Dolphin words store two IDs each, high half first.
fn halves<W: Into<u64>>(
    read: impl Fn(&str) -> Result<W>,
    prefix: &str,
    count: u64,
) -> Result<Vec<u32>> {
    let mut ids = Vec::new();
    for index in 0..count.div_ceil(2) {
        let word = read(&format!("{prefix}_{index}_word"))?.into() as u32;
        ids.extend([word >> 16, word & 65535]);
    }
    ids.truncate(count as usize);
    Ok(ids)
}

fn named_choices(library: &Library, ids: Vec<u32>) -> Result<Vec<Key<Technique>>> {
    ids.into_iter().map(|id| library.native_key(id)).collect()
}

struct TechList {
    owner: usize,
    choices: Vec<u32>,
    controls: [u64; 4],
    unison_available: bool,
}

fn tech_list(read: impl Fn(&str) -> Result<u64>) -> Result<TechList> {
    let controls = unpack(read("party_control_types_word")?);
    let character = ((read("tech_menu_0c_word")? >> 8) & 255) as usize;
    let owner = if read("tech_menu_00_word")? >> 16 >= 13 {
        read("tech_menu_04_word")? & 65535
    } else {
        character as u64
    };
    (owner < 8).require_with(|| format!("invalid Tech list owner {owner}"))?;
    let counts = read(&format!("tech_counts_{}_word", owner / 2))?;
    let count = (counts >> (16 - (owner % 2) * 16)) & 65535;
    (count <= 36).require_with(|| format!("invalid Tech list length {count}"))?;
    let choices = halves(&read, &format!("tech_{owner}_choices"), count)?;
    let unison_available = controls.get(character) == Some(&2)
        && read(&format!("controller_{character}_status_word"))? & 0xff00 != 0;
    Ok(TechList {
        owner: owner as usize,
        controls,
        choices,
        unison_available,
    })
}

fn unison_choices(read: impl Fn(&str) -> Result<u64>, party: u64) -> Result<Vec<u32>> {
    let character = party & 255;
    let active = (party >> 8) & 255;
    ((1..=4).contains(&active) && character < active).require("invalid Unison party selection")?;
    let counts = read(if character < 2 {
        "unison_counts_first_word"
    } else {
        "unison_counts_last_word"
    })?;
    let count = (counts >> if character.is_multiple_of(2) { 16 } else { 0 }) & 65535;
    (count <= 36).require("invalid Unison technique count")?;
    halves(read, &format!("unison_{character}_choices"), count)
}

fn observed_equipment(source: &Value, character: usize) -> Result<Vec<u64>> {
    [0, 1, 2, 4, 5, 3]
        .into_iter()
        .map(|slot| {
            let key = format!("tech_character_{character}_equipment_{}_word", slot / 2);
            Ok((observed_word(source, &key)? >> (16 - slot % 2 * 16)) & 65535)
        })
        .collect()
}

fn observed_inventory(source: &Value) -> Result<BTreeMap<u32, u8>> {
    let mut counts = BTreeMap::new();
    for index in 0..132 {
        let key = match index {
            10 => "ex_gem_inventory_word".into(),
            124 => "ex_max_inventory_word".into(),
            _ => format!("inventory_{index}_word"),
        };
        let packed = observed_word(source, &key)? as u32;
        for (byte, count) in packed.to_be_bytes().into_iter().enumerate() {
            let id = index * 4 + byte as u32;
            if id != 0 && count != 0 {
                counts.insert(id, count);
            }
        }
    }
    Ok(counts)
}

// Every party gate observes the same nine persistent members in original order.
// A view chooses which independent groups of fields belong in that report.
#[derive(Clone, Copy)]
enum MemberView<'a> {
    Equipment,
    Inventory,
    Cooking,
    Ex,
    Tech(&'a Value),
    Unison,
}

fn check_members(
    view: MemberView<'_>,
    party: &Value,
    source: &Value,
    library: &Library,
    passed: &mut bool,
) -> Result<Vec<Value>> {
    use MemberView::*;
    let mut reports = Vec::new();
    for character in 0..9 {
        let member = observed_member(party, character, library)?;
        let prefix = format!("tech_character_{character}");
        let tech = |field: &str| observed_word(source, &format!("{prefix}_{field}_word"));
        let ex =
            |field: &str| observed_word(source, &format!("ex_character_{character}_{field}_word"));
        let mut expected = json!({});
        let mut actual = json!({});
        if matches!(view, Cooking | Tech(_) | Inventory) {
            let vitals = tech("vitals")?;
            let conditions = tech("conditions")?;
            if matches!(view, Cooking) {
                u32::try_from(vitals)?;
                u32::try_from(conditions)?;
            }
            expected = json!({"hp":vitals >> 16, "tp":vitals & 65535, "conditions":conditions});
            actual = json!({"hp":member.hp,"tp":member.tp,
                "conditions":super::inventory_fixture::conditions(&member)});
        }
        if matches!(view, Equipment | Inventory | Tech(_)) {
            expected["equipment"] = json!(named_equipment(source, character, library)?);
            actual["equipment"] = json!(member.equipment);
        }
        if matches!(view, Tech(_) | Unison) {
            let mut shortcuts = Vec::new();
            for index in 0..2 {
                let packed = tech(&format!("shortcuts_{index}"))?;
                for id in [packed >> 16, packed & 65535] {
                    shortcuts.push(optional_original::<Technique>(library, id)?);
                }
            }
            expected["shortcuts"] = json!(shortcuts);
            actual["shortcuts"] = json!(member.active_shortcuts());
        }
        if matches!(view, Tech(_) | Ex) {
            let skills = unpack(ex("skills")?)
                .into_iter()
                .map(|id| optional_original::<Skill>(library, id))
                .collect::<Result<Vec<_>>>()?;
            expected["ex_skills"] = json!(skills);
            actual["ex_skills"] = json!(member.training.ex_skills);
        }
        let mut report = json!({"character":character});
        match view {
            Cooking => {
                let training = block(
                    source,
                    &format!("cooking_character_{character}_training"),
                    6,
                )?
                .into_iter()
                .enumerate()
                .filter(|(_, grade)| *grade != 0)
                .map(|(id, grade)| Ok((library.native_key::<Recipe>(id.try_into()?)?, grade)))
                .collect::<Result<BTreeMap<_, _>>>()?;
                expected["training"] = json!(training);
                actual["training"] = json!(member.cooking);
            }
            Tech(flags) => {
                let assists = tech("assists")?;
                let owners = tech("assist_owners")?;
                let mut slots = Vec::new();
                for i in 0..2 {
                    let owner = (owners >> (24 - i * 8)) & 255;
                    let technique = (assists >> (16 - i * 16)) & 65535;
                    slots.push(if owner == 0 || technique == 0 {
                        Value::Null
                    } else {
                        json!({"character":original_value::<Character>(library,owner)?,
                            "technique":original_value::<Technique>(library,technique)?})
                    });
                }
                expected["assists"] = json!(slots);
                actual["assists"] = json!(member.assist_shortcuts());
                let bits = |name| -> Result<u64> {
                    Ok(tech(&format!("{name}_hi"))? << 32 | tech(&format!("{name}_lo"))?)
                };
                let known = bits("known")?;
                let enabled = bits("enabled")? & known;
                let record = block(source, &format!("{prefix}_learning"), 11)?;
                let ids = inventory_fixture::learning(&record)?;
                (known >> ids.len() == 0).require("learned flags exceed original table")?;
                let keys = |mask| {
                    inventory_fixture::learned(ids, mask, |id| library.native_key::<Technique>(id))
                };
                report["expected_flags"] = json!([keys(known)?, keys(enabled)?]);
                report["actual_flags"] = flags[member.character.as_str()].clone();
                *passed &= report["actual_flags"] == report["expected_flags"];
            }
            Ex => {
                expected["ex_gems"] = json!(unpack(ex("gems")?));
                actual["ex_gems"] = json!(member.training.ex_gems);
                for (field, key) in [
                    ("compounds", "compound_ex_skills"),
                    ("recent_compounds", "recent_compound_ex_skills"),
                ] {
                    let mask = ex(field)?;
                    let ids = (0..24).filter(|i| mask & (1 << i) != 0);
                    expected[key] = json!(
                        compound_keys(library, &member.character, ids)?
                            .into_iter()
                            .collect::<BTreeSet<_>>()
                    );
                }
                actual["compound_ex_skills"] = json!(member.training.compound_ex_skills);
                actual["recent_compound_ex_skills"] =
                    json!(member.training.recent_compound_ex_skills);
            }
            // Single-field reports carry their values directly.
            Equipment | Unison => {
                let field = if matches!(view, Equipment) {
                    "equipment"
                } else {
                    "shortcuts"
                };
                expected = expected[field].take();
                actual = actual[field].take();
            }
            Inventory => {}
        }
        *passed &= expected == actual;
        report["expected"] = expected;
        report["actual"] = actual;
        reports.push(report);
    }
    Ok(reports)
}

fn cooking_state(native: &Value, source: &Value, library: &Library) -> Result<Value> {
    let word = words(source, "Cooking");
    let [full, recipe, chef, last_success] = word("cooking_settings_word")?.to_be_bytes();
    let party = if native["menu"].is_null() {
        // A restartable capture can carry this same persistent state in its checkpoint.
        native
            .get("persistent_party")
            .unwrap_or(&native["checkpoint"]["progress"]["party"])
    } else {
        &native["menu"]["party"]
    };
    party
        .is_object()
        .require("cooking check needs persistent party state")?;
    let (known, selected) =
        inventory_fixture::recipes(word("cooking_known_word")?, recipe, |id| {
            library.native_key::<Recipe>(id)
        })?;
    let expected = json!({"known":known,"full":full != 0,"recipe":selected,
        "last_success":last_success != 0,
        "chef":original_value::<Character>(library,u64::from(chef)+1)?});
    let items = named_inventory(observed_inventory(source)?, library)?;
    let mut passed = party["cooking"] == expected && party["items"] == items;
    let members = check_members(MemberView::Cooking, party, source, library, &mut passed)?;
    Ok(json!({"expected":expected,"actual":party["cooking"],
        "items":{"expected":items,"actual":party["items"]},"members":members,"passed":passed}))
}

impl Screen<'_> {
    fn inventory(self) -> Result<Value> {
        let (menu, library) = (self.menu, self.library);
        registers!(self.source,"inventory_menu"; category="00", position="10", selection="14", choice="18",
            ticks="1c", page="24", transition="28", description="30");
        let mode = selection & 65535;
        let actual = self.slots("menu::items_state::")?;
        // inventory_window::Focus splits the two discard answers.
        let focus = match mode {
            0 => 0,
            1 | 5 | 10 => 1,
            2..=4 => 2,
            6..=8 => 3,
            9 => 4 + i32::from(choice >> 16 == 0),
            _ => anyhow::bail!("unsupported Items observation mode {mode}"),
        };
        let mut expected = json!({"category":category >> 24,
        "row":selection >> 16,"first":position >> 16,"focus":focus,
        "target_ticks":ticks & 255,
        "target_opacity":transition >> 24,"target_closing":i32::from((transition >> 16) & 255 == 6),
        "page_fade":page >> 24,"page_closing":i32::from((page >> 16) & 255 == 4),
        "description_previous":self.item_caption(description)?,
        "description_fade":(description >> 8) & 255});
        if (6..=8).contains(&mode) {
            let original = observed_word(self.source, "inventory_menu_0c_word")?;
            expected["bottle"] = json!(self.item_handle(22)?);
            expected["original_row"] = json!(original >> 16);
            expected["original_first"] = json!(original & 65535);
        }
        if (2..=4).contains(&mode) {
            expected["target"] = json!(choice & 65535);
            expected["target_all"] = json!(i32::from(mode == 3));
            expected["target_equipment"] = json!(i32::from(mode == 4));
        }
        let mut result = self.check("Items", expected, &actual);
        // The mode determines whether a notice and a pending ingredient
        // exist. Missing observations must fail even on an ordinary list.
        result.pair(
            "notice",
            matches!(mode, 5 | 7 | 8 | 10),
            &json!(actual["notice"].as_u64().map(|id| id != 0)),
        );
        result.pair(
            "transform_result",
            mode == 8,
            &json!(
                actual["result"]
                    .as_i64()
                    .filter(|&id| id == -1 || id > 0)
                    .map(|id| id > 0)
            ),
        );
        result.pair(
            "scroll",
            position as i16,
            &json!(drawn(&actual["scroll"], 5, "inventory")?),
        );
        result.pair(
            "items",
            named_inventory(observed_inventory(self.source)?, library)?,
            &menu["party"]["items"],
        );
        self.members(MemberView::Inventory, &mut result)?;
        Ok(result.finish())
    }
}

// Source validation runs before a reused reference is rendered. When the
// library is available, project IDs to names as the registers are decoded.
// This avoids re-reading an intermediate JSON tree to recover numeric IDs.
struct ShopState(Value);

impl ShopState {
    fn observe(source: &Value) -> Result<Self> {
        Self::read(source, None)
    }

    fn read(source: &Value, library: Option<&Library>) -> Result<Self> {
        let item = |id| library.map(|l| l.native_key::<Item>(id)).transpose();
        let observed = words(source, "Shop");
        let word = |offset: u8| observed(&format!("shop_menu_{offset:02x}_word"));
        (observed("scene_flags_word")? >> 24 == 2).require("source shop is not active")?;
        let party = word(4)?;
        let navigation = word(16)?;
        let mode = navigation & 65535;
        let focus = match mode {
            0 => json!("root"),
            1 => json!("categories"),
            2 => json!("items"),
            3 => json!("characters"),
            4 => json!("equipment"),
            5 => {
                (navigation >> 16 <= 1).require("invalid shop confirmation choice")?;
                json!({"confirm":{"yes":navigation >> 16 == 0}})
            }
            6 => json!("empty"),
            _ => anyhow::bail!("invalid shop focus {mode}"),
        };
        let selection = word(20)?;
        let choice = match selection >> 16 {
            0 => "buy",
            1 => "sell",
            2 => "equip",
            3 => "leave",
            other => anyhow::bail!("invalid shop choice {other}"),
        };
        (selection & 65535 < 52).require("invalid shop ID")?;
        matches!(party & 255, 0 | 2).require("invalid shop equipment handoff")?;
        let equipment = party & 255 == 2;
        let visited = [
            observed("visited_shops_first_word")?,
            observed("visited_shops_last_word")?,
        ];
        let mut expected = json!({
            "choice":choice,"focus":focus,
            "fade":word(28)? >> 24,"total":word(24)?,"equipment":equipment,
            "gald":observed("party_gald_word")?,"spent_gald":observed("party_spent_gald_word")?,
            "clock":observed("ui_clock")?
        });
        // Checkout leaves obsolete basket rows behind at Root. Equip uses the same buffer.
        if mode != 0 && !equipment {
            let list = word(8)?;
            let count = list >> 16;
            (count <= 528).require_with(|| format!("invalid shop list length {count}"))?;
            let mut rows = Vec::new();
            for entry in halves(observed, "shop_basket", count.into())? {
                let id = entry >> 6;
                (1..528)
                    .contains(&id)
                    .require_with(|| format!("invalid shop basket item {id}"))?;
                rows.push(json!({"id":item(id)?,"quantity":entry & 63}));
            }
            let position = word(12)?;
            expected["rows"] = json!(rows);
            expected["row"] = json!(list & 65535);
            expected["first"] = json!(position >> 16);
            expected["scroll"] = json!(position as u16 as i16);
            if choice == "sell" {
                (party >> 24 < 7).require("invalid shop category")?;
                expected["category"] = json!(party >> 24);
            }
            if matches!(mode, 3 | 4) {
                expected["character"] = json!((party >> 8) & 255);
            }
        }
        if matches!(mode, 1..=4) && !equipment {
            let description = word(36)?;
            expected["description_previous"] = match (description >> 16) as i16 {
                0 => json!("None"),
                id @ 1..=527 => json!({"Item":item(id as u32)?}),
                category @ -8..=-2 => json!({"Category":-category - 1}),
                other => anyhow::bail!("invalid shop description {other}"),
            };
            expected["description_fade"] = json!((description >> 8) & 255);
        }
        let inventory = observed_inventory(source)?;
        if let Some(library) = library {
            expected["id"] = json!(library.native_key::<Shop>(selection & 65535)?);
            expected["items"] = named_inventory(inventory, library)?;
            let bits = u64::from(visited[0]) | (u64::from(visited[1]) << 32);
            let keys = (0..52u8)
                .filter(|id| bits & (1_u64 << id) != 0)
                .flat_map(inventory_fixture::shop_slots)
                .map(|id| library.native_key::<Shop>(id.into()))
                .collect::<Result<BTreeSet<_>>>()?;
            expected["visited"] = json!(keys);
        }
        Ok(Self(expected))
    }
}

fn shop_state(native: &Value, source: &Value, library: &Library) -> Result<Value> {
    let ShopState(expected) = ShopState::read(source, Some(library))?;
    native["shop"]
        .is_object()
        .require("missing native shop snapshot")?;
    let mut actual = native["shop"].clone();
    actual["equipment"] = json!(native["menu"]["page"] == "Equip");
    actual["clock"] = native["presentation_counter"].clone();
    if expected.get("rows").is_some() {
        actual["scroll"] = json!(drawn(&actual["scroll"], 5, "Shop")?);
    }
    if expected.get("description_fade").is_some() {
        let opacity = actual["description_opacity"]
            .as_u64()
            .context("missing Shop description opacity")?;
        (opacity <= 255).require("invalid Shop description opacity")?;
        // The capture observes memory after drawing; the snapshot retains the drawn opacity.
        actual["description_fade"] = json!((255 - opacity).saturating_sub(16));
    }
    let passed = matching_fields(&actual, &expected);
    Ok(json!({"expected":expected,"actual":actual,"passed":passed}))
}

impl Screen<'_> {
    fn equipment(self) -> Result<Value> {
        let (menu, library) = (self.menu, self.library);
        registers!(self.source,"equipment_menu"; owner="00", selection="04", mode_count="08",
            position="0c", transition="10", description="14");
        let mode = mode_count >> 16;
        let focus = match mode {
            0 => 0,
            1 => 3 + i32::from((owner >> 16) & 255 != 0), // Slash or Thrust
            2 => 1,
            3 => 2,
            _ => anyhow::bail!("invalid Equip mode {mode}"),
        };
        let row = (selection & 65535) as usize;
        // The script lists Arm before the accessories. Counts use equipment slot order.
        let slot = *[0usize, 1, 2, 5, 3, 4, 6]
            .get(row)
            .context("invalid equipment slot")?;
        let mut expected = json!({"focus":focus,"slot":row,
            "parameter":i32::from(owner >> 24 != 0),
            "fade":transition >> 24,"closing":i32::from((transition >> 16) & 255 == 4),
            "previous":self.item_handle(description>>16)?,"caption":(description >> 8) & 255});
        let mut actual = self.slots("menu::equip_state::")?;
        if actual["fade"] == 255 && actual["closing"] == 1 {
            actual["closing"] = json!(0);
        }
        if matches!(mode, 2 | 3) {
            expected["first"] = json!(position >> 16);
            expected["scroll"] = json!(position as u16 as i16);
            actual["scroll"] = json!(drawn(&actual["scroll"], 5, "Equip")?);
        }
        if mode == 3 {
            expected["row"] = json!(selection >> 16);
        }
        let mut result = self.check("Equip", expected, &actual);
        result.pair("character", (owner >> 8) & 255, &menu["character"]);
        result.pair("count", mode_count & 65535, &menu["equipment_counts"][slot]);
        result.pair(
            "inventory",
            named_inventory(observed_inventory(self.source)?, library)?,
            &menu["party"]["items"],
        );
        self.members(MemberView::Equipment, &mut result)?;
        Ok(result.finish())
    }

    fn tech(self, loadout: bool) -> Result<Value> {
        let (menu, library) = (self.menu, self.library);
        let word = |key: &str| observed_word(self.source, key);
        registers!(self.source, "tech_menu"; mode_slot="00", row_target="04", position="08",
            party="0c", transition="14", opacity="18", description="1c", fade="20");
        let mode = mode_slot >> 16;
        // Source modes distinguish opening/closing poses and directional
        // shortcuts. The script keeps direction and the Yes cursor separately.
        let focus = match mode {
            // menu::tech_focus::Focus
            0 => 1,         // Control
            1 => 0,         // Character
            2 | 5 => 8,     // Shortcuts
            3 | 4 | 6 => 2, // List
            7 | 8 => 6,     // CannotForget
            9 | 10 => 7,    // Forget
            11 | 12 => 5,   // Target
            13 => 9,        // AssistCharacter
            14 | 15 => 10,  // AssistList
            _ => anyhow::bail!("unknown Tech mode {mode}"),
        };
        let mut expected = json!({
            "focus":focus, "directions_only":i32::from(matches!(mode, 5|6)),
            "character":(party>>8)&255,"row":row_target >> 16,"first":position >> 16,
        });
        if matches!(mode, 9 | 10) {
            expected["yes"] = json!(i32::from(word("tech_menu_10_word")? >> 24 == 0));
        }
        if matches!(mode, 2 | 5 | 6) || mode >= 13 {
            expected["slot"] = json!(mode_slot & 65535);
        }
        if matches!(mode, 11 | 12) {
            expected["target"] = json!(row_target & 65535);
        }
        if mode >= 13 {
            expected["assist"] = json!(row_target & 65535);
        }
        let actual = self.slots("menu::tech_state::")?;
        let mut result = self.check("Tech", expected, &actual);
        result.pair("character", (party >> 8) & 255, &menu["character"]);
        let mut pose = json!({
            "target_ticks":party & 255,
            "page_fade":transition >> 24,"page_closing":i32::from((transition >> 16) & 255 == 4),
            "scroll":position as i16,
            "description_previous":technique_description(library, description)?,
            "description_fade":fade >> 24,
            "cannot_forget_opacity":(opacity >> 8) & 255,"forget_opacity":opacity & 255
        });
        if mode >= 13 || matches!(mode, 5 | 6) {
            pose["banner_opacity"] = json!(opacity >> 24);
        }
        result.pose(&actual, pose)?;
        let list = tech_list(word)?;
        let choices = named_choices(library, list.choices)?;
        result.report["mode"] = json!(mode);
        if !loadout {
            result.report["scope"] = json!("navigation");
            return Ok(result.finish());
        }
        result.passed &= menu["party"]["formation"]
            .as_array()
            .is_some_and(|f| f.len() as u64 == party >> 24);
        let at_save_point = (word("field_control_flags_word")? >> 16) & 255 == 1;
        result.pair("at_save_point", at_save_point, &menu["at_save_point"]);
        result.pair("choices", choices, &menu["tech_choices"][list.owner]);
        result.pair(
            "controls",
            list.controls,
            &menu["party"]["settings"]["battle_controls"],
        );
        result.pair(
            "unison_available",
            list.unison_available,
            &menu["tech_unison_available"][((party >> 8) & 255) as usize],
        );
        self.members(MemberView::Tech(&menu["tech_flags"]), &mut result)?;
        Ok(result.finish())
    }

    fn unison(self) -> Result<Value> {
        let (menu, library) = (self.menu, self.library);
        let word = |key: &str| observed_word(self.source, key);
        let mode_slot = word("unison_mode_slot_word")?;
        let mode = mode_slot >> 16;
        (mode <= 1).require("invalid Unison menu mode")?;
        let party = word("unison_scroll_party_word")?;
        let character = party & 255;
        let count = (party >> 8) & 255;
        let choices = named_choices(library, unison_choices(word, party)?)?;
        let mut expected = json!({"listing":mode, "slot":mode_slot & 65535});
        if mode == 1 {
            let selection = word("unison_row_first_word")?;
            expected["row"] = json!(selection >> 16);
            expected["first"] = json!(selection & 65535);
        }
        let actual = self.slots("menu::unison_state::")?;
        let mut result = self.check("Unison", expected, &actual);
        result.pair("character", character, &menu["character"]);
        let active = menu["party"]["formation"]
            .as_array()
            .map(|formation| formation.len().min(4));
        result.pair("active", count, &json!(active));
        result.pair(
            "roster",
            count,
            &json!(menu["unison_choices"].as_array().map(Vec::len)),
        );
        let selected = technique_description(library, word("unison_description_word")?)?;
        result.pose(
            &actual,
            json!({"scroll":(party >> 16) as u16 as i16, "description_previous":selected}),
        )?;
        self.members(MemberView::Unison, &mut result)?;
        result.pair(
            "choices",
            choices,
            &menu["unison_choices"][character as usize],
        );
        Ok(result.finish())
    }

    fn ex(self) -> Result<Value> {
        let (menu, library) = (self.menu, self.library);
        let word = |key: &str| observed_word(self.source, key);
        let mode_slot = word("ex_mode_slot_word")?;
        let mode = mode_slot >> 16;
        let selection = word("ex_skill_gem_word")?;
        let scroll = word("ex_compound_scroll_word")?;
        let focus = match mode {
            0..=6 => mode,
            7 => 5, // The script uses Confirm for both empty and occupied slots.
            _ => anyhow::bail!("unknown EX menu mode {mode}"),
        };
        let slot = (mode_slot & 65535) as usize;
        let mut expected = json!({"focus":focus,"slot":slot});
        match mode {
            3 | 5 | 7 => expected["gem"] = json!(selection & 65535),
            4 => expected["skill"] = json!(selection >> 16),
            6 => expected["compound"] = json!(scroll >> 16),
            _ => {}
        }
        if matches!(mode, 2..=5 | 7) {
            expected["first"] = json!(scroll & 65535);
        }
        let (character, member) = ex_member(self.source)?;
        let actual = self.slots("menu::ex_state::view.")?;
        let gems = unpack(word("ex_gem_inventory_word")?);
        let counts = gems
            .into_iter()
            .chain([word("ex_max_inventory_word")? >> 24]);
        if focus == 5 {
            // The source cursor counts only owned levels. The script commits
            // the cached level, which may diverge from the highlighted row.
            let (level, _) = counts
                .clone()
                .enumerate()
                .filter(|(_, count)| *count != 0)
                .nth((selection & 65535) as usize)
                .context("missing EX gem at selected row")?;
            expected["pending_gem"] = json!(level + 1);
            expected["yes"] = json!(i32::from(word("ex_counts_confirm_word")? & 255 == 0));
        }
        let mut result = self.check("ExSkills", expected, &actual);
        result.pair("character", character, &menu["character"]);
        let owner = library.native_key::<Character>((member + 1).try_into()?)?;
        result.pair("owner", &owner, &menu["party"]["formation"][character]);
        if focus == 5 {
            let selected = observed_member(&menu["party"], member, library)?;
            let level = selected
                .active_training()
                .ex_gems
                .get(slot)
                .context("invalid EX gem slot")?;
            result.pair("replacing", mode == 5, &json!(*level != 0));
        }
        menu["party"]["items"]
            .is_object()
            .require("missing EX inventory")?;
        let mut inventory = Vec::new();
        for (id, count) in [40, 41, 42, 43, 496].into_iter().zip(counts) {
            let key = library.native_key::<Item>(id)?;
            let actual = menu["party"]["items"][key.as_str()].as_u64().unwrap_or(0);
            result.passed &= actual == count;
            inventory.push(json!({"item":id,"expected":count,"actual":actual}));
        }
        result.report["inventory"] = json!(inventory);
        self.members(MemberView::Ex, &mut result)?;
        let compounds = ex_compounds(word)?;
        let compounds = compound_keys(library, &owner, compounds)?;
        result.pair("compounds", compounds, &menu["ex_compounds"]);
        let stats_word = |name| word(&format!("ex_character_{member}_{name}_word"));
        let vitals = stats_word("vitals")?;
        let attack = stats_word("attack")?;
        let defense = stats_word("defense_luck")?;
        let accuracy = stats_word("accuracy_evasion")?;
        let stats = json!({"hp":vitals >> 16,"tp":vitals & 65535,
        "slash":attack >> 16,"thrust":attack & 65535,
        "defense":defense >> 16,"luck":defense & 65535,
        "accuracy":accuracy >> 16,"evasion":accuracy & 65535,
        "intelligence":stats_word("intelligence")? >> 16});
        result.passed &= matching_fields(&menu["ex_stats"], &stats);
        result.report["stats"] = json!({"expected":stats,"actual":menu["ex_stats"]});
        Ok(result.finish())
    }
}
fn observed_float(state: &Value, key: &str) -> Result<f64> {
    let value = f32::from_bits(words(state, "float")(key)?);
    value
        .is_finite()
        .require_with(|| format!("nonfinite observation {key}"))?;
    Ok(f64::from(value))
}

fn slot_confirmation(native: &Value, source: &Value, animated: bool) -> Result<Value> {
    let word = words(source, "save");
    let selection = word("save_selection_word")?;
    // Paired recordings use the first memory card. Its zero-based row
    // corresponds directly to the native list, starting at file 001.
    (selection >> 24 == 0).require("unsupported source memory card")?;
    let mode = word("save_mode_word")?;
    let screens = word("save_screen_word")?;
    let screen = screens >> 16;
    let opacity = word("save_popup_alpha_word")? >> 24;
    let page = match mode & 255 {
        0 => "Slots(Save)",
        1 => "Slots(Load)",
        _ => anyhow::bail!("unsupported source save menu mode"),
    };
    let confirming = matches!(screen, 6 | 13 | 14);
    (confirming || animated && screen == 5).require("unsupported source popup screen")?;
    let yes = (mode >> 8) & 255 == 0;
    let answer = if confirming { i32::from(yes) } else { -1 };
    let mut expected = json!({"page":page,"row":(selection >> 16) & 255,
        "answer":answer,"busy":false,"notice":null});
    let menu = &native["menu"];
    let ui = &menu["ui"];
    let mut actual = json!({"page":menu["page"],"row":ui["menu::slots_state::row"],
        "answer":ui["menu::slots_state::answer"],"busy":menu["busy"],"notice":menu["notice"]});
    if animated {
        expected["popup"] = if opacity == 0 {
            Value::Null
        } else {
            (!source["save_popup_content"].is_null())
                .require("popup content was not observed before dismissal")?;
            json!({"content":source["save_popup_content"],"opacity":opacity})
        };
        let alpha = &ui["menu::popup_state::opacity"];
        actual["popup"] = if alpha == 0 {
            Value::Null
        } else {
            json!({"opacity":alpha,"content":{
                "kind":ui["menu::popup_state::kind"],
                "row":ui["menu::popup_state::row"],
                "yes":ui["menu::popup_state::yes"],
            }})
        };
    }
    let passed = expected == actual && (animated || opacity == 255 && confirming);
    Ok(
        json!({"expected":expected,"actual":actual,"source_screen":screen,"source_opacity":opacity,"passed":passed}),
    )
}
#[derive(Clone, Copy, PartialEq)]
enum Prompt {
    Save,
    Action,
    Skit,
}

struct PromptSample {
    field: bool,
    visible: bool,
    alpha: u64,
    remaining: u64,
    id: Option<u64>,
}

impl Prompt {
    // Capture reuse and the comparison must require the same conditional
    // words. The save prompt shares the action registers even when hidden.
    fn read(self, word: impl Fn(&str) -> Result<u64>) -> Result<PromptSample> {
        let suppressed = word("field_control_flags_word")? >> 24 != 0;
        let scene = word("scene_flags_word")?;
        let (prefix, id) = match self {
            Self::Skit => ("skit_prompt", "skit_id"),
            _ => ("action_prompt", "action_prompt"),
        };
        let alpha = word(&format!("{prefix}_alpha"))?;
        let remaining = word(&format!("{prefix}_remaining"))?;
        let visible = !suppressed && alpha != 0;
        Ok(PromptSample {
            field: scene >> 24 == 0 && scene & 0x7f == 7,
            visible,
            alpha,
            remaining,
            id: (visible || self == Self::Save)
                .then(|| word(id))
                .transpose()?,
        })
    }
}

fn field_prompt(
    kind: Prompt,
    native: &Value,
    source: &Value,
    library: Option<&Library>,
) -> Result<Value> {
    let name = match kind {
        Prompt::Save => "save",
        Prompt::Action => "action",
        Prompt::Skit => "skit",
    };
    let sample = kind.read(|key| observed_word(source, key))?;
    let PromptSample {
        alpha,
        remaining,
        visible,
        field: source_field,
        id,
    } = sample;
    (alpha <= 255
        && remaining < if kind == Prompt::Skit { 1800 } else { 30 }
        && (kind != Prompt::Save || id == Some(23)))
    .require_with(|| format!("source action is not a supported {name} prompt"))?;
    let mut expected = Value::Null;
    if visible {
        let text = if remaining < 19 {
            (remaining + 1) * 12
        } else {
            255
        };
        expected = json!({"opacity":alpha,"text_opacity":text});
        match kind {
            Prompt::Save => {}
            Prompt::Action => expected["id"] = json!(id),
            Prompt::Skit => {
                expected["id"] = original_value::<content_assets::skit::document::Definition>(
                    library.context("skit prompt comparison requires the source namespace")?,
                    id.context("missing skit ID")?,
                )?
            }
        }
    }
    let mut actual = native.get(format!("{name}_prompt")).cloned();
    if let Some(Value::Object(value)) = &mut actual {
        value.remove("title"); // Text is checked by the image gate.
    }
    let native_phase = native
        .get("effect_counter")
        .and_then(Value::as_u64)
        .context("missing native prompt phase")?;
    let source_phase =
        observed_word(source, "presentation_counter").context("missing source prompt phase")?;
    let native_field = ["menu", "shop", "skit"]
        .into_iter()
        .all(|key| native[key].is_null());
    let blink_matches = (source_field && native_field)
        .then_some(!visible || native_phase & 32 == source_phase & 32);
    let not_checked_reason = blink_matches
        .is_none()
        .then_some("a nonfield scene retains the previous prompt presentation");
    Ok(
        json!({"expected":expected,"actual":actual,"blink_matches":blink_matches,
        "not_checked_reason":not_checked_reason,
        "field_presentation":{"native_active":native_field,"source_active":source_field},
        "passed":actual.as_ref().is_some_and(|p| *p == expected)
            && native_field == source_field && blink_matches.unwrap_or(true)}),
    )
}

fn vector_error(native: &Value, source: &Value, prefix: &str) -> Result<f64> {
    let values = native.as_array().context("missing native vector")?;
    (values.len() == 3).require("invalid native vector")?;
    let mut error = 0f64;
    for (value, axis) in values.iter().zip(["x", "y", "z"]) {
        let native = value.as_f64().context("invalid native coordinate")?;
        error =
            error.max((native - observed_float(source, &format!("{prefix}_{axis}_bits"))?).abs());
    }
    Ok(error)
}
impl Fixture {
    fn verify(&self, base: &Path) -> Result<PathBuf> {
        let path = reject_links(&base.join(&self.path))?;
        check_hash(&path, &self.sha256)?;
        Ok(path)
    }
}
fn check_hash(path: &Path, expected: &str) -> Result<()> {
    (file_hash(path)? == expected)
        .require_with(|| format!("fixture hash differs: {}", path.display()))
}
pub(super) fn file_hash(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    let path = reject_links(path)?;
    fs::symlink_metadata(&path)?
        .is_file()
        .require_with(|| format!("expected regular file: {}", path.display()))?;
    let mut file = BufReader::with_capacity(65_536, fs::File::open(path)?);
    while let bytes @ [_, ..] = file.fill_buf()? {
        hash.update(bytes);
        let len = bytes.len();
        file.consume(len);
    }
    Ok(hash_text(hash.finalize().into()))
}
fn validate_name(name: &str) -> Result<()> {
    (!name.is_empty()
        && name.len() <= 64
        && (name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')))
    .require("invalid case name")
}
fn verify_named_start(library: &Library, start: &Start, state: &Value) -> Result<()> {
    (state["field"]
        == original_value::<content_assets::field::document::Definition>(
            library,
            u64::from(start.map_id),
        )?)
    .require("paired field differs")?;
    (state["progress"]["script_globals"][16].as_i64() == Some(i64::from(start.story)))
        .require("paired story differs")?;
    verify_pose(start, &state["position"], &state["heading"])
}
fn verify_pose(start: &Start, position: &Value, heading: &Value) -> Result<()> {
    (position.as_array().is_some_and(|p| {
        p.len() == 3
            && p.iter().zip(start.position).all(|(a, b)| {
                a.as_f64()
                    .is_some_and(|a| (a - f64::from(b)).abs() <= 0.001)
            })
    }) && heading
        .as_f64()
        .is_some_and(|a| (a - f64::from(start.heading)).abs() <= 0.001))
    .require("paired player pose differs")
}
pub(super) fn run_logged(command: &mut Process, log: &Path) -> Result<()> {
    let file = fs::File::create(log)?;
    let status = command.stdout(file.try_clone()?).stderr(file).status()?;
    status
        .success()
        .require_with(|| format!("replay process failed ({status}); see {}", log.display()))
}

#[cfg(test)]
#[path = "../../../crates/game/tests/common/menu_fixture.rs"]
mod test_source;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_captures_follow_the_current_step_schedule() {
        let replay = json!({"version":2,"steps":[
            {"do":"capture","name":"initial"},
            {"do":"hold","keys":["right"],"updates":20},
            {"do":"wait","until":{"kind":"field_ready"},"max_updates":120},
            {"do":"capture","name":"returned"}
        ]});
        assert_eq!(replay_captures(&replay).unwrap(), ["initial", "returned"]);
        for invalid in [
            json!({"version":1,"updates":20,"captures":{"0":"initial"}}),
            json!({"version":2,"steps":[]}),
            json!({"version":2,"steps":[{"do":"capture"}]}),
            json!({"version":2,"steps":[{"do":"capture","name":"recording"}]}),
        ] {
            assert!(replay_captures(&invalid).is_err());
        }
    }

    #[test]
    fn dismissed_save_prompt_keeps_its_row_as_the_selection_moves() -> Result<()> {
        let source = json!({
            "save_selection_word":8 << 16, "save_screen_word":5 << 16,
            "save_mode_word":0, "save_popup_alpha_word":96 << 24,
            "save_popup_content":{"kind":2, "row":7, "yes":0},
        });
        let mut native = json!({"menu":{
            "page":"Slots(Save)", "busy":false, "notice":null,
            "ui":{
                "menu::slots_state::row":8, "menu::slots_state::answer":-1,
                "menu::popup_state::opacity":96, "menu::popup_state::kind":2,
                "menu::popup_state::row":7, "menu::popup_state::yes":0,
            },
        }});
        assert_eq!(slot_confirmation(&native, &source, true)?["passed"], true);
        native["menu"]["ui"]["menu::popup_state::row"] = json!(8);
        assert_eq!(slot_confirmation(&native, &source, true)?["passed"], false);
        Ok(())
    }

    #[test]
    fn catalogue_previews_require_every_animated_mesh() -> Result<()> {
        let model: Vec<content_assets::model_preview::PreviewPart> =
            serde_json::from_value(json!([
                {"mesh":"body.glb","animation":0},
                {"mesh":"gear.glb","animation":1}
            ]))?;
        let mut preview = json!({"parts":[
            {"mesh":"body.glb","ready":true,"animation_slot":0,
                "animation_duration_ticks":48,"animation_sample_ticks":17},
            {"mesh":"gear.glb","ready":true,"animation_slot":1,
                "animation_duration_ticks":48,"animation_sample_ticks":17}
        ]});
        let matches = |preview: &Value| preview_clocks_match(preview, &model, 17., 48.);
        assert!(matches(&preview));
        preview["parts"][1]["animation_duration_ticks"] = Value::Null;
        assert!(!matches(&preview));
        preview["parts"].as_array_mut().unwrap().pop();
        assert!(!matches(&preview));
        Ok(())
    }

    #[test]
    fn status_observations_compare_focus_without_requiring_the_list_window() {
        for (selection, focus, page, opacity) in [(0, 0, "Status", 0), (0x101, 1, "Titles", 255)] {
            let source = json!({
                "status_menu_00_word":selection, "status_menu_page_word":0,
                "status_menu_08_word":3 << 24, "status_menu_50_word":opacity << 8,
                "status_menu_60_word":0xffff0000u32, "ui_clock":17,
            });
            let mut native = json!({"presentation_counter":17,"menu":{
                "page":page,"character":0,"ui":{
                    "menu::status_state::details":0,"menu::status_state::focus":focus,
                    "menu::status_state::row":3,"menu::status_state::first":1,
                    "menu::status_state::fade":0,"menu::status_state::closing":0,
                    "menu::status_state::previous":-1,"menu::status_state::portrait_fade":0,
                    "menu::status_state::title_opacity":opacity,"menu::status_state::title_closing":0,
                }
            }});
            assert_eq!(status_state(&native, &source).unwrap()["passed"], true);
            for other in [json!(2), Value::Null] {
                native["menu"]["ui"]["menu::status_state::focus"] = other;
                assert_eq!(status_state(&native, &source).unwrap()["passed"], false);
            }
        }
    }

    fn inventory_words(source: &mut Value, first: u32) {
        for index in 0..132 {
            let key = match index {
                10 => "ex_gem_inventory_word".into(),
                124 => "ex_max_inventory_word".into(),
                _ => format!("inventory_{index}_word"),
            };
            source[key] = json!(if index == 0 { first } else { 0 });
        }
    }

    #[test]
    fn cooking_observations_do_not_require_a_restartable_checkpoint() {
        let mut source = json!({"cooking_settings_word":0,"cooking_known_word":0});
        inventory_words(&mut source, 0);
        for character in 0..9 {
            source[format!("tech_character_{character}_vitals_word")] = json!((100 << 16) | 10);
            source[format!("tech_character_{character}_conditions_word")] = json!(0);
            for index in 0..6 {
                source[format!("cooking_character_{character}_training_{index}_word")] = json!(0);
            }
        }
        let (_root, library) = test_source::library_with(|_| Ok(())).unwrap();
        let data =
            content_assets::session::SessionData::prepare(&library, &Default::default()).unwrap();
        let mut party = resonance_events::party::Party::new(&data, Default::default()).unwrap();
        party.items.clear();
        for member in &mut party.members {
            member.hp = 100;
            member.tp = 10;
            member.cooking.clear();
        }
        let field = resonance_game::field::FieldCheckpoint {
            allow_incomplete_scripts: false,
            field: data.initial.start_field.clone(),
            new_game_plus: false,
            position: [0.; 3],
            heading: 0.,
            camera: None,
            progress: resonance_events::SavedProgress::new(party.clone()),
            played_ticks: 0,
        };
        let header = resonance_formats::save::Header {
            version: resonance_formats::save::VERSION,
            label: "Paired fixture".into(),
            location: "Field fixture".into(),
            played_ticks: 0,
            saved_unix_seconds: 0,
        };
        let encoded = resonance_formats::save::encode(
            &header,
            &resonance_game::Checkpoint::Field(field.clone()),
        )
        .unwrap();
        let mut saved: resonance_formats::save::Save<resonance_game::Checkpoint> =
            resonance_formats::save::decode(&encoded).unwrap();
        observe!(field_checkpoint(&mut saved.state).unwrap().field => field.field);
        use resonance_formats::save::{VERSION, decode};
        let original: Value = serde_json::from_slice(&encoded).unwrap();
        for (version, state) in [
            (VERSION - 1, original["state"].clone()),
            (VERSION, serde_json::to_value(&field).unwrap()),
        ] {
            let mut wire = original.clone();
            wire["header"]["version"] = json!(version);
            wire["state"] = state;
            let bytes = serde_json::to_vec(&wire).unwrap();
            assert!(decode::<resonance_game::Checkpoint>(&bytes).is_err());
        }
        let mut progress = field.progress.clone();
        progress.party.travel.overworld = Some(content_assets::overworld::TravelState {
            world: content_assets::overworld::World::Sylvarant,
            position: content_assets::overworld::Position::from_map([0.; 3]).unwrap(),
            heading: 0.,
            camera_yaw: 0.,
            alternate_perspective: false,
            map_display: Default::default(),
            mount: content_assets::overworld::Mount::Foot,
            altitude: 0.,
        });
        let mut world = resonance_game::Checkpoint::World(resonance_game::overworld::Checkpoint {
            progress,
            played_ticks: 0,
        });
        assert!(field_checkpoint(&mut world).is_err());
        let party = serde_json::to_value(party).unwrap();
        let mut native = json!({"persistent_party":party,"checkpoint":null,"menu":null});
        observe!(cooking_state(&native, &source, &library).unwrap()["passed"] => true);
        native["persistent_party"]["members"][0]["hp"] = json!(99);
        observe!(cooking_state(&native, &source, &library).unwrap()["passed"] => false);
        native["persistent_party"] = party.clone();
        native["menu"] = json!({"party":party});
        native["menu"]["party"]["items"] = json!({test_source::item(1).as_str():1});
        observe!(cooking_state(&native, &source, &library).unwrap()["passed"] => false);
        native["menu"] = Value::Null;
        native["checkpoint"] = json!({"progress":{"party":party}});
        native["persistent_party"] = Value::Null;
        assert!(cooking_state(&native, &source, &library).is_err());
        native.as_object_mut().unwrap().remove("persistent_party");
        observe!(cooking_state(&native, &source, &library).unwrap()["passed"] => true);
    }

    #[test]
    fn shop_gate_checks_money_and_baskets_without_reading_inactive_shared_storage() {
        // Halo after selling one Apple Gel: 450 Gald, 100 spent, three gels remain.
        let mut source = json!({
            "presentation_counter":37351,"ui_clock":37784,"scene_flags_word":0x02000087,
            "shop_menu_04_word":0x00030000,"shop_menu_08_word":0x00030000,
            "shop_menu_0c_word":0,"shop_menu_10_word":2,"shop_menu_14_word":0x00010001,
            "shop_menu_18_word":0,"shop_menu_1c_word":0,"shop_menu_24_word":0x0000e000,
            "shop_basket_0_word":0x004000c0,"shop_basket_1_word":0x02c00000,
            "party_gald_word":450,"party_spent_gald_word":100,
            "visited_shops_first_word":2,"visited_shops_last_word":0
        });
        inventory_words(&mut source, 3 << 16);
        let frame: Frame = serde_json::from_value(json!({
            "name":"sale","native":"sale","dolphin_vi":1641,"shop_state":true
        }))
        .unwrap();
        verify_frame_observations(&frame, &source).unwrap();
        let (_root,library) = test_source::library_with(|root| {
            test_source::write(root,"items/test-011/item.jsonc",&json!({"category":"article","text":{"name":"Item 11","description":""}}))?;
            test_source::write(root,"bindings/items.jsonc",&(1..=7).chain([11]).map(|id|(id.to_string(),test_source::item(id))).collect::<BTreeMap<_,_>>())?;
            test_source::write(root,"shops/test/shop.jsonc",&json!({"name":"Shop","stock":{
                (test_source::item(1).to_string()):0,(test_source::item(3).to_string()):1,(test_source::item(11).to_string()):2}}))?;
            test_source::write(root,"bindings/shops.jsonc",&json!({"1":"shops/test"}))
        }).unwrap();
        let native = json!({"presentation_counter":37784,"menu":null,"shop":{
            "id":"shops/test","choice":"sell","focus":"items","row":0,"first":0,"category":0,
            "rows":[{"id":test_source::item(1),"quantity":0},{"id":test_source::item(3),"quantity":0},{"id":test_source::item(11),"quantity":0}],
            "total":0,"fade":0,"scroll":0,"description_previous":"None","description_opacity":15,
            "gald":450,"spent_gald":100,"visited":["shops/test"],"items":{test_source::item(1).as_str():3}
        }});
        observe!(shop_state(&native, &source, &library).unwrap()["passed"] => true);
        for (key, value) in [
            ("gald", json!(400)),
            ("spent_gald", json!(0)),
            ("items", json!({test_source::item(1).as_str():4})),
        ] {
            let mut wrong = native.clone();
            wrong["shop"][key] = value;
            observe!(shop_state(&wrong, &source, &library).unwrap()["passed"] => false);
        }
        let mut wrong = native.clone();
        wrong["shop"]["rows"][0]["quantity"] = json!(1);
        observe!(shop_state(&wrong, &source, &library).unwrap()["passed"] => false);
        for key in source.as_object().unwrap().keys() {
            let mut missing = source.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert!(
                verify_frame_observations(&frame, &missing).is_err(),
                "accepted missing {key}"
            );
        }
        let mut overflow = source.clone();
        overflow["party_gald_word"] = json!(u64::from(u32::MAX) + 1);
        assert!(ShopState::observe(&overflow).is_err());
        source["shop_menu_10_word"] = json!(0);
        source["shop_menu_14_word"] = json!(0x00020001);
        source["shop_menu_04_word"] = json!(0x00030002);
        source["shop_menu_1c_word"] = json!(0xff000002_u32);
        source.as_object_mut().unwrap().remove("shop_basket_0_word");
        source.as_object_mut().unwrap().remove("shop_basket_1_word");
        let mut equipment = native;
        equipment["menu"] = json!({"page":"Equip"});
        equipment["shop"]["choice"] = json!("equip");
        equipment["shop"]["focus"] = json!("root");
        equipment["shop"]["fade"] = json!(255);
        observe!(shop_state(&equipment, &source, &library).unwrap()["passed"] => true);
        equipment["menu"] = Value::Null;
        observe!(shop_state(&equipment, &source, &library).unwrap()["passed"] => false);
    }

    fn prompt(scene: u32, effects: u32, presentation: u32) -> (Value, Value) {
        let source = json!({
            "presentation_counter":32,"field_control_flags_word":0,"scene_flags_word":scene,
            "action_prompt":1,"action_prompt_alpha":255,"action_prompt_remaining":29,
        });
        let native = json!({
            "effect_counter":effects,"presentation_counter":presentation,
            "action_prompt":{"id":1,"opacity":255,"text_opacity":255},
        });
        (source, native)
    }

    #[test]
    fn prompt_blink_checks_the_absolute_rendered_effect_phase() {
        let (source, mut native) = prompt(0x87, 32, 0);
        observe!(field_prompt(Prompt::Action, &native, &source, None).unwrap()["passed"] => true);
        native["effect_counter"] = json!(0);
        native["presentation_counter"] = json!(32);
        observe!(
            field_prompt(Prompt::Action, &native, &source, None).unwrap()["blink_matches"] => false,
        );
        native.as_object_mut().unwrap().remove("effect_counter");
        assert!(field_prompt(Prompt::Action, &native, &source, None).is_err());
    }

    #[test]
    fn modal_prompt_checks_preserve_scene_and_content_gates() {
        for (scene, modal) in [(0x01000087, "menu"), (0x02000087, "shop"), (0x8b, "skit")] {
            let (source, mut native) = prompt(scene, 0, 32);
            native[modal] = json!({});
            let result = field_prompt(Prompt::Action, &native, &source, None).unwrap();
            assert_eq!(result["passed"], true);
            assert!(result["blink_matches"].is_null());
            assert!(result["not_checked_reason"].is_string());
            native[modal] = Value::Null;
            observe!(
                field_prompt(Prompt::Action, &native, &source, None).unwrap()["passed"] => false,
            );
            native[modal] = json!({});
            native["action_prompt"]["opacity"] = json!(254);
            observe!(
                field_prompt(Prompt::Action, &native, &source, None).unwrap()["passed"] => false,
            );
        }
    }

    #[test]
    fn reused_observations_require_every_requested_transition_word() {
        let mut frame: Frame = serde_json::from_value(json!({
            "name":"opening", "native":"opening", "dolphin_vi":183,
        }))
        .unwrap();
        let missing = |frame: &Frame, source: &Value, expected: &str| {
            let error = verify_frame_observations(frame, source).unwrap_err();
            assert!(
                error.to_string().contains(expected),
                "expected {expected}, got {error}"
            );
        };
        let mut source = json!({"presentation_counter":37734});
        assert!(verify_frame_observations(&frame, &source).is_ok());
        source["ui_clock"] = json!(38267);
        frame.figurine_state = true;
        source["figurine_mode_row_word"] = json!(0);
        source["figurine_selection_scroll_word"] = json!(0);
        source["figurine_scroll_count_word"] = json!(19);
        missing(&frame, &source, "figurine_fade_word");
        frame.figurine_state = false;
        frame.skit_prompt = true;
        missing(&frame, &source, "field_control_flags_word");
        frame.skit_prompt = false;
        frame.tech_navigation_state = true;
        source["ui_clock"] = json!(38267);
        for offset in (0..=0x20).step_by(4) {
            source[format!("tech_menu_{offset:02x}_word")] = json!(0);
        }
        source["party_control_types_word"] = json!(0);
        source["tech_counts_0_word"] = json!(0);
        assert!(verify_frame_observations(&frame, &source).is_ok());
        source.as_object_mut().unwrap().remove("tech_menu_18_word");
        missing(&frame, &source, "tech_menu_18_word");
        source["tech_menu_18_word"] = json!(0);
        source["tech_counts_0_word"] = json!(3 << 16);
        source["tech_0_choices_0_word"] = json!(0);
        missing(&frame, &source, "tech_0_choices_1_word");
        source["tech_0_choices_1_word"] = json!(0);
        source["party_control_types_word"] = json!(2 << 24);
        missing(&frame, &source, "controller_0_status_word");
        source["controller_0_status_word"] = json!(0);
        assert!(verify_frame_observations(&frame, &source).is_ok());
        // Assist lists belong to the target, independently of the selected character.
        source["tech_menu_00_word"] = json!(13 << 16);
        source["tech_menu_04_word"] = json!(3);
        source["tech_counts_1_word"] = json!(1);
        missing(&frame, &source, "tech_3_choices_0_word");
        source["tech_3_choices_0_word"] = json!(0);
        assert!(verify_frame_observations(&frame, &source).is_ok());
        frame.tech_navigation_state = false;
        frame.inventory_state = true;
        for offset in [0x00, 0x10, 0x14, 0x18, 0x1c, 0x24, 0x28, 0x30] {
            source[format!("inventory_menu_{offset:02x}_word")] = json!(0);
        }
        missing(&frame, &source, "inventory_0_word");
        source["inventory_menu_14_word"] = json!(6);
        missing(&frame, &source, "inventory_menu_0c_word");
    }
}
