//! Prepared ordinary-item resources and a borrowed view of the session inventory.
use anyhow::{Context, Result};
use resonance_battle::{ActorId, item};
use std::collections::BTreeMap;

/// Menu observations borrow the same Party that the synchronous release spends.
/// Live conditions, availability and vitals belong to Battle.
pub struct Inventory<'a> {
    pub party: &'a resonance_events::party::Party,
    pub menus: &'a resonance_content::menu_data::MenuData,
    pub font: Option<&'a resonance_content::font::BitmapFont>,
    pub roster: &'a [(ActorId, resonance_content::characters::Key)],
}
impl Inventory<'_> {
    pub fn name(&self, owner: &resonance_content::characters::Key) -> Result<String> {
        let member = self
            .party
            .member(owner)
            .context("missing inventory actor owner")?;
        Ok(member.rendered_name(self.menus, self.font)?.into_owned())
    }
}

/// The picker, simulation, inventory and notices all use the same one-based handle.
pub(super) fn policies(
    menus: &resonance_content::menu_data::MenuData,
) -> Result<BTreeMap<u16, item::Policy>> {
    menus
        .items
        .values()
        .enumerate()
        .filter_map(|(handle, entry)| entry.battle_use.map(|policy| (handle, policy)))
        .map(|(handle, policy)| Ok((resonance_content::menu_data::ui_handle(handle)?, policy)))
        .collect()
}
