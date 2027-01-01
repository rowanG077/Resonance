//! Run a saved benchmark case without a window, display server or audio device.
//! `RESONANCE_BENCH_WINDOWED=1` runs it in a window on the desktop instead.
use resonance_content::Required;
#[path = "common/benchmark.rs"]
mod benchmark;
use resonance_presentation::PerformanceProbe;
fn main() -> anyhow::Result<()> {
    use anyhow::Context as _;
    use std::path::PathBuf;
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().expect("ASSETS"));
    let output = PathBuf::from(args.next().expect("OUTPUT"));
    let case: serde_json::Value =
        serde_json::from_slice(&std::fs::read(args.next().expect("CASE"))?)?;
    let (resolution, benchmark) = benchmark::measurement(&mut args, 90)?;
    args.next().is_none().require("unexpected argument")?;
    let save = PathBuf::from(
        case["save"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("case needs a save path"))?,
    );
    let replay = serde_json::from_value(case["replay"].clone())?;
    let encounter = case
        .get("encounter")
        .map(|battle| {
            benchmark::formation(
                &root,
                serde_json::from_value(battle["formation"].clone()).context("formation")?,
                serde_json::from_value(battle["arena"].clone()).context("arena")?,
            )
        })
        .transpose()?;
    // `RESONANCE_BENCH_AA` (for example `Off` or `Msaa4`) overrides the
    // default 2x MSAA for comparisons.
    let anti_aliasing = match std::env::var("RESONANCE_BENCH_AA") {
        Ok(mode) => serde_json::from_value(serde_json::Value::String(mode))?,
        Err(_) => resonance_content::menu_data::AntiAliasing::Msaa2,
    };
    // `RESONANCE_BENCH_TITLE` runs the title screen instead of the case.
    let mut probe = PerformanceProbe {
        offscreen: true,
        anti_aliasing: Some(anti_aliasing),
        ..Default::default()
    };
    if std::env::var_os("RESONANCE_BENCH_TITLE").is_none() {
        probe.offscreen = !std::env::var_os("RESONANCE_BENCH_WINDOWED").is_some_and(|v| v != "0");
        probe.benchmark = Some(benchmark);
        probe.checkpoint = Some((&save, encounter));
        probe.replay = Some(&replay);
    }
    probe.run(&root, &output, resolution)
}
