use super::*;

pub(super) fn track<'a>(
    files: &'a Files,
    normal: &resonance_content::battle_rules::Normal,
) -> Result<&'a resonance_content::battle_normal::Attack> {
    use resonance_content::action::{Definition, Execution};
    let action = files.catalogue::<Definition>()?.get(&normal.action)?;
    let Execution::Normal { track } = &action.execution else {
        bail!("{} has no normal attack track", normal.action);
    };
    Ok(track)
}
