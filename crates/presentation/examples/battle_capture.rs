//! Silent battle scene capture through the ordinary scene owner.
use anyhow::{Context as ContextExt, Result};
use resonance_content::Required;
use resonance_content::library::Library;
use resonance_events::battle::{DefeatPolicy, Encounter, Setup};
use std::{fs, path::PathBuf};

fn main() -> Result<()> {
    let mut classic_lighting = false;
    let mut positional = Vec::new();
    for arg in std::env::args().skip(1) {
        if arg == "--classic-lighting" {
            (!classic_lighting).require("duplicate --classic-lighting")?;
            classic_lighting = true;
        } else {
            (!arg.starts_with("--")).require_with(|| format!("unknown option {arg}"))?;
            positional.push(arg);
        }
    }
    let mut args = positional.into_iter();
    let save = PathBuf::from(args.next().context(
        "SAVE REPLAY OUTPUT ASSETS FORMATION ARENA [RESOLUTION [ROUTE [MUSIC [DEFEAT]]]] [--classic-lighting]",
    )?);
    let replay = args.next().context("REPLAY")?;
    let output = PathBuf::from(args.next().context("OUTPUT")?);
    let root = PathBuf::from(args.next().context("ASSETS")?);
    let library = Library::open(&root, &[])?;
    let formations = args
        .next()
        .context("FORMATION")?
        .split(',')
        .map(|value| {
            library.native_key::<resonance_content::battle_rules::Formation>(
                value.parse::<u16>()?.into(),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let original_arena = args.next().context("ARENA")?.parse::<u16>()?;
    let arena = library.native_key::<resonance_content::battle_stage::document::Definition>(
        original_arena.into(),
    )?;
    let resolution = args
        .next()
        .map(|s| s.parse())
        .transpose()
        .map_err(anyhow::Error::msg)?
        .unwrap_or_default();
    let route = args
        .next()
        .map(|value| -> Result<[i32; 5]> {
            value
                .split(',')
                .map(str::parse)
                .collect::<Result<Vec<_>, _>>()?
                .try_into()
                .map_err(|_| anyhow::anyhow!("ROUTE requires five comma-separated integers"))
        })
        .transpose()?
        .unwrap_or([0; 5]);
    let music = args
        .next()
        .filter(|value| value != "none")
        .map(|value| library.native_key::<resonance_content::music::Definition>(value.parse()?))
        .transpose()?;
    let defeat = match args.next().as_deref() {
        None | Some("resume_event") => DefeatPolicy::ResumeEvent,
        Some("game_over") => DefeatPolicy::GameOver,
        Some(_) => anyhow::bail!("DEFEAT must be resume_event or game_over"),
    };
    args.next().is_none().require("unexpected argument")?;
    let encounter = Setup {
        encounter: if formations.len() == 1 {
            Encounter::Formation(formations[0].clone())
        } else {
            Encounter::Combined(formations)
        },
        arena,
        defeat,
        music,
        route,
    };
    resonance_presentation::CheckpointRecordingOptions {
        assets: root,
        output,
        saves: resonance_presentation::SaveOptions {
            load: Some(save),
            ..Default::default()
        },
        encounter: Some(encounter),
        resolution,
        classic_lighting,
        paranoid: true,
        ..Default::default()
    }
    .record(&serde_json::from_slice(&fs::read(replay)?)?)
}
