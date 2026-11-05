//! Silent consecutive-frame rendering diagnostic, including uncapped redraws.
#[path = "effect_sequence.rs"]
mod sequence;

fn main() -> anyhow::Result<()> {
    sequence::main()
}
