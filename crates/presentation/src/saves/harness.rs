//! Shared device-free application setup for save menus and scenario replay.
use super::*;
use std::{fs, path::Path};

pub(super) fn app(
    root: &Path,
    checkpoint: &Path,
    output: &Path,
    resolution: crate::Resolution,
) -> Result<App> {
    app_with_saves(
        root,
        output,
        SaveOptions {
            directory: Some(output.join("slots")),
            load: Some(checkpoint.into()),
        },
        resolution,
    )
}
pub(super) fn app_with_saves(
    root: &Path,
    output: &Path,
    saves: SaveOptions,
    resolution: crate::Resolution,
) -> Result<App> {
    app_with_target(
        root,
        output,
        saves,
        &CheckpointRecordingOptions {
            resolution,
            paranoid: true,
            ..Default::default()
        },
        false,
    )
}

pub(super) fn app_with_target(
    root: &Path,
    output: &Path,
    saves: SaveOptions,
    options: &CheckpointRecordingOptions<'_>,
    window: bool,
) -> Result<App> {
    ensure!(!output.exists(), "probe output must be a fresh directory");
    fs::create_dir_all(output)?;
    let (mut app, _) = crate::build_app_with_display(
        crate::RunOptions {
            mods: options.mods.to_vec(),
            assets: root.into(),
            reveal: saves.load.is_none(),
            saves,
            presentation_start: None,
            replay: None,
            capture_at: None,
            capture: (!window).then(|| output.join("unused.png")),
            silent: true,
            paranoid: options.paranoid,
            skip_intro: true,
            record_playthrough: None,
            record_title_ticks: 0,
            skip_battles: false,
            allow_incomplete_scripts: false,
            speculative: false,
        },
        options.resolution,
    )?;
    if !window {
        bevy::app::ScheduleRunnerPlugin::run_loop(std::time::Duration::ZERO).build(&mut app);
    }
    Ok(app)
}
