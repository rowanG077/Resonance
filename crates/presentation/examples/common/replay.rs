//! Both entry points exercise the same replay parser and scene driver.
use anyhow::{Context as _, Result};
use resonance_content::Required;
use resonance_presentation::CheckpointRecordingOptions;
use std::path::PathBuf;

pub fn parse(
    mut args: impl Iterator<Item = String>,
    checkpoint: bool,
) -> Result<(CheckpointRecordingOptions, PathBuf)> {
    let mut options = CheckpointRecordingOptions::default();
    let mut positional = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--window" if checkpoint => {
                (!options.window).require("duplicate --window")?;
                options.window = true;
            }
            "--gamepad" if !checkpoint => options.gamepad = true,
            "--classic-lighting" => {
                (!options.classic_lighting).require("duplicate --classic-lighting")?;
                options.classic_lighting = true;
            }
            "--paranoid" => {
                (!checkpoint || !options.paranoid).require("duplicate --paranoid")?;
                options.paranoid = true;
            }
            "--mod" | "--save-directory" if checkpoint || arg == "--mod" => {
                let path = args
                    .next()
                    .filter(|s| !s.starts_with("--"))
                    .with_context(|| format!("{arg} PATH"))?;
                if arg == "--mod" {
                    options.mods.push(path.into());
                } else {
                    options
                        .saves
                        .directory
                        .is_none()
                        .require("duplicate --save-directory")?;
                    options.saves.directory = Some(path.into());
                }
            }
            _ => {
                (!arg.starts_with("--")).require_with(|| format!("unknown option {arg}"))?;
                positional.push(arg);
            }
        }
    }
    let mut args = positional.into_iter();
    if checkpoint {
        options.saves.load=Some(args.next().context(
           "SAVE REPLAY.json OUTPUT [COOKED_ROOT] [WIDTHxHEIGHT] [--mod PATH] [--save-directory PATH] [--paranoid] [--window] [--classic-lighting]"
        )?.into());
    }
    let spec = args.next().context(if checkpoint {
        "REPLAY.json"
    } else {
        "REPLAY.json OUTPUT [COOKED_ROOT] [WIDTHxHEIGHT] [--mod PATH] [--gamepad] [--paranoid] [--classic-lighting]"
    })?;
    options.output = args.next().context("OUTPUT")?.into();
    options.assets = args
        .next()
        .unwrap_or_else(|| "local/steam-assets".into())
        .into();
    if let Some(resolution) = args.next() {
        options.resolution = resolution.parse().map_err(anyhow::Error::msg)?;
    }
    args.next().is_none().require_with(|| {
        format!(
            "unexpected {} argument",
            if checkpoint { "replay" } else { "scenario" }
        )
    })?;
    Ok((options, spec.into()))
}

pub fn run(checkpoint: bool) -> Result<()> {
    let (options, spec) = parse(std::env::args().skip(1), checkpoint)?;
    options.record(&serde_json::from_slice(&std::fs::read(spec)?)?)
}
