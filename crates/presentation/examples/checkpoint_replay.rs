//! Replay a free-control save offline or through a silent live window.
#[path = "common/replay.rs"]
mod replay;

fn main() -> anyhow::Result<()> {
    replay::run(true)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    fn parse(args: &[&str]) -> anyhow::Result<resonance_presentation::CheckpointRecordingOptions> {
        super::replay::parse(args.iter().map(|arg| (*arg).to_owned()), true)
            .map(|(options, _)| options)
    }

    #[test]
    fn default_tolerant_and_explicit_paranoid_share_other_options() {
        let normal = parse(&["save", "replay.json", "output"]).unwrap();
        assert!(!normal.paranoid);
        assert!(!normal.classic_lighting);
        assert!(normal.mods.is_empty());
        let strict = parse(&[
            "--paranoid",
            "--mod",
            "base",
            "save",
            "replay.json",
            "output",
            "assets",
            "640x480",
            "--save-directory",
            "slots",
            "--classic-lighting",
            "--mod",
            "patch",
        ])
        .unwrap();
        resonance_content::observe!(
            strict.paranoid,
            strict.classic_lighting,
            strict.mods => [PathBuf::from("base"), PathBuf::from("patch")],
            strict.saves.directory => Some(PathBuf::from("slots")),
            strict.resolution => resonance_presentation::Resolution::default(),
        );
    }

    #[test]
    fn invalid_options_are_errors_in_both_modes() {
        for mode in [vec![], vec!["--paranoid"]] {
            let base = ["save", "replay.json", "output"];
            for suffix in [
                vec!["--typo"],
                vec!["--classic-lighting", "--classic-lighting"],
                vec!["--mod"],
                vec!["--mod", "--window"],
                vec!["--save-directory"],
                vec!["--save-directory", "--paranoid"],
            ] {
                let args = base
                    .iter()
                    .copied()
                    .chain(mode.iter().copied())
                    .chain(suffix)
                    .collect::<Vec<_>>();
                assert!(parse(&args).is_err());
            }
        }
        assert!(parse(&["save", "replay.json", "output", "--paranoid", "--paranoid"]).is_err());
    }
}
