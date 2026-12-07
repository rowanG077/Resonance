//! Image output, delivery and completion signals shared by the capture tools.
use anyhow::Result;
use bevy::{prelude::*, render::view::screenshot::ScreenshotCaptured};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

/// Writes may arrive after a timeout. Track failures and the total successful
/// count independently of the token for a particular held frame.
#[derive(Default)]
pub(super) struct Writes {
    pub failed: AtomicBool,
    pub written: AtomicU32,
}
pub(super) enum Delivery {
    Required(&'static str),
    Probe,
    Exit(Arc<AtomicBool>),
    Window(Arc<Writes>),
    Held(Arc<Writes>, Arc<AtomicBool>, serde_json::Value),
}
impl Delivery {
    pub fn to(self, path: PathBuf) -> impl Fn(On<ScreenshotCaptured>, MessageWriter<AppExit>) {
        move |event, mut exit| {
            let metadata = match &self {
                Self::Held(_, _, metadata) => Some(metadata),
                _ => None,
            };
            let result = write(&event.image, &path, metadata);
            match &self {
                Self::Required(context) => result.expect(context),
                Self::Exit(completed) => {
                    result.unwrap();
                    completed.store(true, Ordering::Release);
                    exit.write(AppExit::Success);
                }
                Self::Held(writes, completed, _) => match result {
                    Ok(()) => {
                        writes.written.fetch_add(1, Ordering::Release);
                        completed.store(true, Ordering::Release);
                    }
                    Err(error) => {
                        error!("New Game screenshot failed: {error:#}");
                        writes.failed.store(true, Ordering::Release);
                    }
                },
                Self::Window(writes) if result.is_ok() => {
                    writes.written.fetch_add(1, Ordering::Release);
                }
                Self::Window(_) | Self::Probe => {
                    if let Err(error) = result {
                        if matches!(self, Self::Probe) {
                            error!("Fixed-resolution probe screenshot failed: {error:#}");
                        } else {
                            error!("Window replay screenshot: {error:#}");
                        }
                        exit.write(AppExit::error());
                    }
                }
            }
        }
    }
}

pub(super) fn write(
    image: &Image,
    path: &Path,
    metadata: Option<&serde_json::Value>,
) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    image.clone().try_into_dynamic()?.save(path)?;
    if let Some(metadata) = metadata {
        fs::write(
            path.with_extension("json"),
            serde_json::to_vec_pretty(metadata)?,
        )?;
    }
    Ok(())
}
