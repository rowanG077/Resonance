use resonance_content::Required;
#[path = "common/benchmark.rs"]
mod benchmark;
use resonance_presentation::PerformanceProbe;
fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let root = std::env::var_os("RESONANCE_TEST_ASSETS")
        .map_or_else(|| "local/steam-assets".into(), std::path::PathBuf::from);
    let output = args.next().expect("output directory");
    let (size, benchmark) = benchmark::measurement(&mut args, 120)?;
    let save = args.next().map(std::path::PathBuf::from);
    let checkpoint = if let Some(save) = save.as_deref() {
        let formation: u16 = args.next().expect("FORMATION").parse()?;
        let arena = args.next().expect("ARENA").parse()?;
        Some((
            save,
            Some(benchmark::formation(&root, formation.into(), arena)?),
        ))
    } else {
        None
    };
    let replay = args
        .next()
        .map(|path| -> anyhow::Result<_> { Ok(serde_json::from_slice(&std::fs::read(path)?)?) })
        .transpose()?;
    args.next().is_none().require("unexpected argument")?;
    PerformanceProbe {
        benchmark: Some(benchmark),
        checkpoint,
        replay: replay.as_ref(),
        ..Default::default()
    }
    .run(&root, std::path::Path::new(&output), size)
}
