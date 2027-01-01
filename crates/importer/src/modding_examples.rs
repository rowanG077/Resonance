//! Install the authored Ghost Wolf layer directly from the import executable.
use crate::prelude::*;

pub(crate) fn ghost_wolf(stage: &Path) -> Result<()> {
    macro_rules! bundled {
        ($path:literal) => {
            (
                $path,
                include_bytes!(concat!("../../../mods/ghost-wolf/", $path)).as_slice(),
            )
        };
    }
    for (path, bytes) in [
        bundled!("mod.jsonc"),
        bundled!("README.md"),
        bundled!("battle/artes/ghost-wolf/action.jsonc"),
        bundled!("battle/artes/ghost-wolf/arte.jsonc"),
        bundled!("battle/artes/ghost-wolf/ghost-wolf.glb"),
        bundled!("battle/effects/ghost-wolf/finisher/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/impact/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/launch/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/release/effect.jsonc"),
        bundled!("battle/effects/ghost-wolf/vapor/effect.jsonc"),
        bundled!("battle/unison.patch.jsonc"),
        bundled!("characters/lloyd/learning.patch.jsonc"),
    ] {
        stage.save_bytes(path, bytes)?;
    }
    Ok(())
}
