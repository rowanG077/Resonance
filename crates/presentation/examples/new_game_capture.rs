//! Run a semantic scenario from the normal New Game entry without output devices.
#[path = "common/replay.rs"]
mod replay;

fn main() -> anyhow::Result<()> {
    replay::run(false)
}
