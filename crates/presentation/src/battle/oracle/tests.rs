use super::{Observation, Oracle, Trace, compare};
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_content::requirements;
use serde_json::json;
use std::{collections::BTreeSet, fs, path::PathBuf, process::Command};

const CONTACT: &[&str] = &["owner", "target", "clock", "presentation_clock"];

pub(super) fn condition_branch(trace: &Trace, attempts: &[serde_json::Value]) -> Vec<bool> {
    attempts
        .iter()
        .map(|attempt| {
            trace.events.iter().any(|event| {
                event["kind"] == "condition_changed"
                    && event.agrees(attempt, CONTACT)
                    && event.condition_transition(&attempt["condition"]) == Some((false, true))
            })
        })
        .collect()
}

fn require_source_admission(source: &Trace) -> Result<()> {
    ensure!(
        !source.frames.is_empty(),
        "source trace has no execution window"
    );
    ensure!(
        source.setup["input"]["bound_admission_after_updates"].is_u64(),
        "source capture has no witnessed requested action admission; gaps: {:?}; other selection: {}",
        source.incomplete_observations,
        source.assessment["other_selection"],
    );
    Ok(())
}

#[test]
fn unadmitted_source_prelude_is_a_capture_failure() {
    let mut source = Trace {
        case: "enemy:219:2".into(),
        setup: json!({"input":{"button":"neutral"}}),
        frames: vec![json!({"combat_tick":3})],
        events: vec![],
        assessment: json!({"other_selection":{"selected":1,"expected":2}}),
        incomplete_observations: vec!["requested action admission was not observed".into()],
    };
    let error = require_source_admission(&source).unwrap_err().to_string();
    assert!(error.contains("source capture has no witnessed requested action admission"));
    assert!(error.contains("requested action admission was not observed"));
    source.setup["input"]["bound_admission_after_updates"] = json!(3);
    assert!(require_source_admission(&source).is_ok());
    source.frames.clear();
    assert!(require_source_admission(&source).is_err());
}

#[test]
fn initial_navigation_preserves_uninitialized_entry_targets_only() {
    let roster = [json!({"address":100}), json!({"address":200})];
    let select = |target: u32, action: u32, initial: bool| {
        let row = json!({"target":target,"action":[action]});
        super::initial_navigation_target(&row, &roster, initial)
    };
    assert!(select(0, 13, true).unwrap().is_none());
    for (target, action, initial) in [(0, 13, false), (0, 3, true), (300, 3, true)] {
        assert!(select(target, action, initial).is_err());
    }
    assert_eq!(select(200, 3, true).unwrap().unwrap().index(), 1);
}

/// Explicitly run the catalogue, or a deterministic shard of it, against Dolphin.
/// A case stays in the report when setup, execution or observation fails.
#[test]
#[ignore = "requires cooked assets, a Dolphin disc/checkpoint and an explicit output directory"]
fn every_arte_matches_dolphin() -> Result<()> {
    const MAX_UPDATES: u32 = 60 * 60;
    const OFFENSIVE_STAT: u16 = 400;
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let env = |name| std::env::var_os(name).map(|path| repo.join(path));
    let python = |script: &str| {
        let mut command = Command::new("python3");
        command
            .current_dir(&repo)
            .arg(repo.join("tools/oracle").join(script));
        command
    };
    fn report_to(path: PathBuf, value: &impl serde::Serialize) -> Result<()> {
        fs::write(&path, serde_json::to_vec_pretty(value)?)
            .with_context(|| format!("write {}", path.display()))
    }
    let assets = env("RESONANCE_TEST_ASSETS").unwrap_or_else(|| repo.join("local/steam-assets"));
    let output = env("RESONANCE_ARTE_OUTPUT").context("set RESONANCE_ARTE_OUTPUT")?;
    ensure!(
        !output.exists(),
        "preserve existing output: {}",
        output.display()
    );
    fs::create_dir_all(&output)?;
    let mut oracle = Oracle::load(&assets)?;
    // Optional branch discovery is bounded and uses the same CPU-only oracle/cache.
    // The inclusive range matches independently witnessed chance branches.
    let native_seeds = std::env::var("RESONANCE_ARTE_NATIVE_SEEDS")
        .ok()
        .map(|range| -> Result<_> {
            let (first, last) = range
                .split_once("..")
                .context("native seeds must be FIRST..LAST (inclusive)")?;
            let first: u64 = first.parse()?;
            let last: u64 = last.parse()?;
            requirements!("native seed selection requires 1–64 candidates" =>
                first <= last, last - first < 64
            );
            Ok(first..=last)
        })
        .transpose()?;
    let mut all = oracle.cases()?;
    let catalogue: serde_json::Value = serde_json::from_slice(&fs::read(
        repo.join("tools/oracle/cases/battle-artes.json"),
    )?)?;
    let excluded: BTreeSet<String> =
        serde_json::from_value(catalogue["excluded_comparisons"].clone())?;
    all.retain(|case| !excluded.contains(&case.id));
    let filter = std::env::var("RESONANCE_ARTE_CASES").unwrap_or_default();
    let requested: BTreeSet<_> = filter.split(',').filter(|id| !id.is_empty()).collect();
    for id in &requested {
        ensure!(all.iter().any(|case| case.id == *id), "unknown arte {id}");
    }
    let shard = std::env::var("RESONANCE_ARTE_SHARD").unwrap_or_else(|_| "0/1".into());
    let (index, count) = shard.split_once('/').context("shard must be INDEX/COUNT")?;
    let (index, count): (usize, usize) = (index.parse()?, count.parse()?);
    ensure!(count > 0 && index < count, "invalid shard {shard}");
    let cases: Vec<_> = all
        .iter()
        .filter(|case| requested.is_empty() || requested.contains(case.id.as_str()))
        .skip(index)
        .step_by(count)
        .collect();
    ensure!(!cases.is_empty(), "empty catalogue selection");
    report_to(
        output.join("inventory.json"),
        &json!({
                "catalogue_count": all.len(), "shard": shard,
                "selected": cases.iter().map(|case| &case.id).collect::<Vec<_>>()
        }),
    )?;
    let reference = if let Some(path) = env("RESONANCE_ARTE_REFERENCE") {
        path
    } else {
        let reference = output.join("dolphin");
        let disc = std::env::var_os("RESONANCE_DOLPHIN_DISC")
            .context("set RESONANCE_DOLPHIN_DISC or RESONANCE_ARTE_REFERENCE")?;
        let generated = output.join("cases.json");
        report_to(generated.clone(), &cases)?;
        let mut bridge = python("arte_equivalence.py");
        bridge
            .arg("--assets")
            .arg(&assets)
            .arg("--disc")
            .arg(disc)
            .arg("--output")
            .arg(&reference)
            .arg("--cases-file")
            .arg(generated)
            .arg("--max-vis")
            .arg(MAX_UPDATES.to_string())
            .arg("--offense")
            .arg(OFFENSIVE_STAT.to_string());
        // Retain individual failures from a partial batch and still run native cases.
        let status = bridge.status().context("start Dolphin arte bridge")?;
        fs::write(output.join("dolphin-exit.txt"), status.to_string())?;
        reference
    };

    let mut report = Vec::new();
    for case in cases {
        let id = case.id.replace(':', "-");
        let directory = output.join(&id);
        fs::create_dir(&directory)?;
        let mut stage = "capture";
        let mut source_observations_complete = None;
        let mut native_observations_complete = None;
        let result = (|| -> Result<()> {
            let path = reference.join(id).join("trace.json");
            let mut source: Trace = serde_json::from_slice(
                &fs::read(&path)
                    .with_context(|| format!("missing source trace {}", path.display()))?,
            )?;
            source_observations_complete = Some(source.incomplete_observations.is_empty());
            require_source_admission(&source)?;
            stage = "replay";
            // Bound a single action to one minute of simulation, including cleanup.
            let native = if let Some(seeds) = &native_seeds {
                let effects = source.setup.list::<serde_json::Value>("chance_effects")?;
                let conditions = source
                    .setup
                    .list::<serde_json::Value>("chance_conditions")?;
                let stun = source.setup["contact_stun"]
                    .as_array()
                    .is_some_and(|values| !values.is_empty());
                requirements! {
                    "observed random inputs cannot be combined with seed selection" =>
                        source.setup.get("random_inputs").is_none();
                    "seed selection requires independently witnessed chance branches" =>
                        stun || !effects.is_empty() || !conditions.is_empty();
                }
                for binding in &effects {
                    requirements!("conditional effect lacks its witnessed callback attempts" =>
                        binding["owner"].is_u64(), binding["bank"].is_string(), binding["program"].is_u64(),
                        binding["attempts"].as_array().is_some_and(|attempts| !attempts.is_empty())
                    );
                }
                for (attempt, applied) in conditions
                    .iter()
                    .zip(condition_branch(&source, &conditions))
                {
                    requirements!("conditional ailment lacks its witnessed contact outcome" =>
                        attempt["condition"].is_string(), attempt["applied"]==applied,
                        attempt["chance_percent"].as_u64().is_some_and(|p| (1..100).contains(&p)),
                        CONTACT.iter().all(|&key|attempt[key].is_u64()),
                        source.events_of("hit").any(|event|event.agrees(attempt,CONTACT)
                            && event["hp_change"].as_i64().is_some_and(|loss|loss<0))
                    );
                }
                let branch = |trace: &Trace| {
                    json!({
                        "contact_stun": if stun { trace.setup["contact_stun"].clone() } else { serde_json::Value::Null },
                        "effects": select!(trace.events, kind = "program_started").filter(|event| effects.iter().any(|binding| event.agrees(binding, &["owner","bank","program"]))).collect::<Vec<_>>(),
                        "conditions": condition_branch(trace, &conditions),
                    })
                };
                let expected = branch(&source);
                let mut attempts = Vec::new();
                let mut selected = None;
                for seed in seeds.clone() {
                    source.setup["native_seed"] = json!(seed);
                    let candidate = oracle.run(case, &source, MAX_UPDATES);
                    let observed = candidate.as_ref().ok().map(branch);
                    let matched = observed.as_ref() == Some(&expected);
                    attempts.push(json!({
                        "native_seed":seed, "branch":observed, "matched":matched,
                        "error":candidate.as_ref().err().map(|error| format!("{error:#}")),
                    }));
                    report_to(
                        directory.join("seed-selection.json"),
                        &json!({
                                "source_seed":source.setup["seed"], "expected":expected,
                                "attempts":attempts, "selected_native_seed":matched.then_some(seed),
                        }),
                    )?;
                    let candidate = candidate?;
                    if matched {
                        selected = Some(candidate);
                        break;
                    }
                }
                let selected =
                    selected.context("no candidate matched the witnessed chance branch")?;
                fs::write(
                    directory.join("replay-source.json"),
                    serde_json::to_vec(&source)?,
                )?;
                selected
            } else {
                oracle.run(case, &source, MAX_UPDATES)?
            };
            fs::write(directory.join("native.json"), serde_json::to_vec(&native)?)?;
            stage = "observation";
            let damage = python("damage_envelope.py")
                .arg("--normalize-native")
                .arg(directory.join("native.json"))
                .output()
                .context("start independent native damage envelope")?;
            ensure!(
                damage.status.success(),
                "native damage observation: {}",
                String::from_utf8_lossy(&damage.stderr)
            );
            let native: Trace = serde_json::from_slice(&fs::read(directory.join("native.json"))?)?;
            native_observations_complete = Some(native.incomplete_observations.is_empty());
            stage = if source_observations_complete == Some(false)
                || native_observations_complete == Some(false)
            {
                "observation"
            } else {
                "comparison"
            };
            if let Some(expected) = source.setup.get("contact_stun") {
                requirements!("contact stun outcomes differ" =>
                    native.setup.get("contact_stun") == Some(expected)
                );
            }
            compare::equivalent(&source, &native)?;
            Ok(())
        })();
        let error = result.err().map(|error| format!("{error:#}"));
        eprintln!("{}: {}", case.id, error.as_deref().unwrap_or("equivalent"));
        report.push(json!({
            "case": case.id,
            "equivalent": error.is_none(),
            "stage": if error.is_none() { "complete" } else { stage },
            "source_observations_complete": source_observations_complete,
            "native_observations_complete": native_observations_complete,
            "error": error,
        }));
        report_to(output.join("report.json"), &report)?;
    }
    let failed = report
        .iter()
        .filter(|row| row["error"] != serde_json::Value::Null)
        .count();
    ensure!(
        failed == 0,
        "{failed}/{} arte comparisons failed; {}",
        report.len(),
        output.display()
    );
    Ok(())
}
